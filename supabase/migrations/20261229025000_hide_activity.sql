-- A user may hide when they are here. They then do not see it of others.

alter table private.presence add column hidden boolean not null default false;

-- As before, without those who hide it, and nothing for a caller who does.
create or replace function private.check_in() returns table (user_id uuid, seconds bigint)
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  -- Of somebody who hides it, the time is not kept either.
  insert into private.presence as p (user_id) values (v_me)
    on conflict on constraint presence_pkey do update set seen_at = now()
    where not p.hidden;
  if not found then
    return;
  end if;
  return query
    select p.user_id, greatest(extract(epoch from now() - p.seen_at), 0)::bigint
    from public.friendships f
    join private.presence p
      on p.user_id = case when f.low_id = v_me then f.high_id else f.low_id end
    where v_me in (f.low_id, f.high_id) and f.accepted and not p.hidden;
end;
$$;

create function private.set_activity_shown(p_shown boolean) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  insert into private.presence as p (user_id, hidden) values (private.me(), not p_shown)
    on conflict on constraint presence_pkey do update
    set hidden = excluded.hidden, seen_at = now()
    where p.hidden <> excluded.hidden;
end;
$$;

create function private.activity_shown() returns boolean
language sql stable security definer set search_path = ''
as $$
  select not exists (
    select 1 from private.presence p where p.user_id = private.me() and p.hidden
  )
$$;

create function public.set_activity_shown(p_shown boolean) returns void
language sql security invoker set search_path = ''
as $$ select private.set_activity_shown(p_shown) $$;
create function public.activity_shown() returns boolean
language sql stable security invoker set search_path = ''
as $$ select private.activity_shown() $$;

revoke all on function
  private.set_activity_shown(boolean), private.activity_shown(),
  public.set_activity_shown(boolean), public.activity_shown()
  from public, anon, authenticated, service_role;
grant execute on function
  private.set_activity_shown(boolean), private.activity_shown(),
  public.set_activity_shown(boolean), public.activity_shown()
  to authenticated;
