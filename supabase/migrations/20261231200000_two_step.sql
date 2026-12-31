-- Two-step verification: after the password or Google, a code from an
-- authenticator app. Supabase Auth keeps the app's secret (auth.mfa_factors) and
-- marks a session that gave a code with the claim aal = aal2. It hands out
-- a token without the code, too: what follows makes such a token worth nothing
-- for those who turned this on.
--
-- The next migration puts public.check_session before every request.
--
-- Errors the app explains: CW038 the code is missing, CW039 nothing to recover.

-- Whether the caller gave their code, or has none to give.
create function private.gave_code() returns boolean
language sql stable security definer set search_path = ''
as $$
  select coalesce(auth.jwt() ->> 'aal', '') = 'aal2' or not exists (
    select 1 from auth.mfa_factors where user_id = auth.uid() and status = 'verified'
  )
$$;

-- What stands in for the authenticator app when it is lost.
create table private.recovery_codes (
  user_id uuid primary key references public.profiles (id) on delete cascade,
  hash text not null,
  -- Wrong ones in a row, and when the last one was.
  wrong integer not null default 0,
  wrong_at timestamptz
);
alter table private.recovery_codes enable row level security;
revoke all on private.recovery_codes from public, anon, authenticated, service_role;

-- Makes a code of twenty digits, which takes the place of an earlier one. Only
-- right after a code of the authenticator app.
create function private.new_recovery_code() returns text
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_code text;
begin
  if coalesce(auth.jwt() ->> 'aal', '') <> 'aal2' or not exists (
    select 1 from jsonb_array_elements(coalesce(auth.jwt() -> 'amr', '[]'::jsonb)) a
    where a ->> 'method' = 'totp'
      and (a ->> 'timestamp')::bigint > extract(epoch from now()) - 600
  ) then
    raise exception 'enter a code first' using errcode = 'CW007';
  end if;
  if not exists (select 1 from auth.mfa_factors where user_id = v_me and status = 'verified') then
    raise exception 'two-step verification is off' using errcode = 'CW039';
  end if;
  select string_agg((get_byte(b.bytes, i) % 10)::text, '') into v_code
    from (select extensions.gen_random_bytes(20) as bytes) b, generate_series(0, 19) i;
  insert into private.recovery_codes (user_id, hash)
    values (v_me, extensions.crypt(v_code, extensions.gen_salt('bf', 8)))
    on conflict (user_id) do update set hash = excluded.hash, wrong = 0, wrong_at = null;
  return v_code;
end;
$$;

-- Turns two-step verification off for whoever has the recovery code, which works
-- once. After five wrong ones in a row each takes ten minutes of waiting. False,
-- not an error, for a wrong one: an error would undo the count.
create function private.use_recovery_code(p_code text) returns boolean
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_known private.recovery_codes;
begin
  select * into v_known from private.recovery_codes where user_id = v_me for update;
  if not found then
    return false;
  end if;
  if v_known.wrong >= 5 and v_known.wrong_at > now() - interval '10 minutes' then
    raise exception 'too many wrong codes' using errcode = 'CW029';
  end if;
  if extensions.crypt(p_code, v_known.hash) is distinct from v_known.hash then
    update private.recovery_codes set wrong = wrong + 1, wrong_at = now() where user_id = v_me;
    return false;
  end if;
  delete from auth.mfa_factors where user_id = v_me;
  delete from private.recovery_codes where user_id = v_me;
  return true;
end;
$$;

create function public.new_recovery_code() returns text
language sql security invoker set search_path = ''
as $$ select private.new_recovery_code() $$;
create function public.use_recovery_code(p_code text) returns boolean
language sql security invoker set search_path = ''
as $$ select private.use_recovery_code(p_code) $$;

-- Before every request of the Data API. A recovery code is for whoever cannot
-- give the other one. Definer, as nobody signed out may use the private schema.
create function public.check_session() returns void
language plpgsql stable security definer set search_path = ''
as $$
begin
  if not private.gave_code()
    and coalesce(current_setting('request.path', true), '') <> '/rpc/use_recovery_code' then
    raise exception 'the code of two-step verification is missing' using errcode = 'CW038';
  end if;
end;
$$;

-- Files and Realtime do not pass there: policies that no other policy makes up
-- for. Once per query, not per row.
create policy "a code comes first" on storage.objects
  as restrictive to authenticated
  using ((select private.gave_code())) with check ((select private.gave_code()));
create policy "a code comes first" on realtime.messages
  as restrictive to authenticated
  using ((select private.gave_code())) with check ((select private.gave_code()));
create policy "a code comes first" on public.messages
  as restrictive to authenticated
  using ((select private.gave_code())) with check ((select private.gave_code()));
create policy "a code comes first" on public.user_sync
  as restrictive to authenticated
  using ((select private.gave_code())) with check ((select private.gave_code()));

revoke all on function private.gave_code(), private.new_recovery_code(), private.use_recovery_code(text),
  public.new_recovery_code(), public.use_recovery_code(text), public.check_session()
  from public, anon, authenticated, service_role;
grant execute on function private.gave_code(), private.new_recovery_code(), private.use_recovery_code(text),
  public.new_recovery_code(), public.use_recovery_code(text) to authenticated;
-- PostgREST calls it as whoever asks.
grant execute on function public.check_session() to anon, authenticated, service_role;
