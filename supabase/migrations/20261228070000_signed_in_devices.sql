-- The devices an account is signed in on: their list, and signing them out.
--
-- A device is a session of Supabase Auth. What is kept of one here goes with
-- it, however it ends: signing out, a new password, or the functions below.

create table private.session_devices (
  session_id uuid primary key references auth.sessions (id) on delete cascade,
  name text not null check (char_length(name) between 1 and 80)
);
alter table private.session_devices enable row level security;
revoke all on private.session_devices from public, anon, authenticated, service_role;

-- A device signed out gets no more notifications. Null: registered before
-- this migration, until the app is opened there again.
alter table private.push_devices
  add column session_id uuid references auth.sessions (id) on delete cascade;
create index push_devices_session_idx on private.push_devices (session_id);

-- The caller's session. An access token outlives its session by up to its
-- hour; such a token has none here.
create function private.my_session() returns uuid
language sql stable security definer set search_path = ''
as $$
  select s.id from auth.sessions s
  where s.id = (auth.jwt() ->> 'session_id')::uuid and s.user_id = auth.uid()
$$;

-- As before, with the session. A session that has ended registers nothing.
create or replace function private.register_device(p_token text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_session uuid := private.my_session();
begin
  if v_session is null then
    raise exception 'the session has ended' using errcode = '42501';
  end if;
  insert into private.push_devices (token, user_id, session_id) values (p_token, v_me, v_session)
    on conflict (token) do update
      set user_id = excluded.user_id, session_id = excluded.session_id, updated_at = now();
  delete from private.push_devices where token in (
    select token from private.push_devices
    where user_id = v_me order by updated_at desc, token = p_token desc offset 10
  );
end;
$$;

-- Says what device the caller's session is on.
create function private.name_session(p_name text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_name text := left(trim(p_name), 80);
begin
  perform private.me();
  if v_name <> '' then
    insert into private.session_devices (session_id, name)
      select s, v_name from private.my_session() s where s is not null
      on conflict (session_id) do update set name = excluded.name;
  end if;
end;
$$;

-- The caller's sessions: this one first, then by when each was last in use,
-- to about an hour. No name: the app there is older than this migration.
create function private.list_sessions()
returns table (id uuid, name text, created_at timestamptz, last_at timestamptz, current boolean)
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_session uuid := private.my_session();
begin
  return query
    select s.id, d.name, s.created_at,
           greatest(s.created_at, s.refreshed_at at time zone 'utc') as last_at,
           s.id is not distinct from v_session as current
    from auth.sessions s
    left join private.session_devices d on d.session_id = s.id
    where s.user_id = v_me and (s.not_after is null or s.not_after > now())
    order by 5 desc, 4 desc;
end;
$$;

-- Ends one other session of the caller, or all others. Not from a session
-- that has itself been ended: its token must not sign out the others.
create function private.end_sessions(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_session uuid := private.my_session();
begin
  if v_session is null then
    raise exception 'the session has ended' using errcode = '42501';
  end if;
  delete from auth.sessions s
    where s.user_id = v_me and s.id <> v_session and (p_id is null or s.id = p_id);
  -- Those of no known session may be of the device to sign out.
  delete from private.push_devices d where d.user_id = v_me and d.session_id is null;
end;
$$;

create function public.name_session(p_name text) returns void
language sql security invoker set search_path = ''
as $$ select private.name_session(p_name) $$;
create function public.list_sessions()
returns table (id uuid, name text, created_at timestamptz, last_at timestamptz, current boolean)
language sql stable security invoker set search_path = ''
as $$ select * from private.list_sessions() $$;
create function public.end_sessions(p_id uuid default null) returns void
language sql security invoker set search_path = ''
as $$ select private.end_sessions(p_id) $$;

revoke all on function
  private.my_session(), private.name_session(text), private.list_sessions(), private.end_sessions(uuid),
  public.name_session(text), public.list_sessions(), public.end_sessions(uuid)
  from public, anon, authenticated, service_role;
grant execute on function
  private.name_session(text), private.list_sessions(), private.end_sessions(uuid),
  public.name_session(text), public.list_sessions(), public.end_sessions(uuid)
  to authenticated;
