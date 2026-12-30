-- Notifications of friend requests, as `push` sends those of messages.

-- When somebody was last told of a person's request: who asks, takes it back
-- and asks again must not ring the other's phone each time.
create table private.request_notices (
  asker_id uuid not null references public.profiles (id) on delete cascade,
  user_id uuid not null references public.profiles (id) on delete cascade,
  told_at timestamptz not null default now(),
  primary key (asker_id, user_id)
);
create index request_notices_user_idx on private.request_notices (user_id);
alter table private.request_notices enable row level security;
revoke all on private.request_notices from public, anon, authenticated, service_role;

-- A request must not fail because nobody can be told of it.
create function private.request_push() returns trigger
language plpgsql security definer set search_path = ''
as $$
declare
  v_user uuid := case when new.requested_by = new.low_id then new.high_id else new.low_id end;
begin
  if not exists (select 1 from private.push_devices where user_id = v_user)
    or private.is_quiet(v_user, null) then
    return null;
  end if;
  insert into private.request_notices as n (asker_id, user_id) values (new.requested_by, v_user)
    on conflict (asker_id, user_id) do update set told_at = now()
      where n.told_at < now() - interval '1 day';
  if found then
    perform private.push(jsonb_build_object('asker_id', new.requested_by, 'user_id', v_user));
  end if;
  return null;
exception when others then
  raise warning 'push: %', sqlerrm;
  return null;
end;
$$;
create trigger request_push after insert on public.friendships
  for each row when (not new.accepted) execute function private.request_push();

-- The devices to tell of a request; none once it was answered or taken back.
create function private.request_push_targets(p_asker_id uuid, p_user_id uuid)
returns table (token text, title text, body text)
language sql stable security definer set search_path = ''
as $$
  select d.token,
         case when d.hides then 'Wave' else 'Lời mời kết bạn' end,
         case when d.hides then 'Bạn có lời mời kết bạn mới'
              else coalesce(n.name, p.display_name) || ' muốn kết bạn với bạn' end
  from public.friendships f
  join public.profiles p on p.id = p_asker_id
  join private.push_devices d on d.user_id = p_user_id
  left join public.nicknames n on n.user_id = p_user_id and n.other_id = p_asker_id
  where f.low_id = least(p_asker_id, p_user_id) and f.high_id = greatest(p_asker_id, p_user_id)
    and f.requested_by = p_asker_id and not f.accepted
    and not private.is_quiet(p_user_id, null);
$$;
create function public.request_push_targets(p_asker_id uuid, p_user_id uuid)
returns table (token text, title text, body text)
language sql stable security invoker set search_path = ''
as $$ select * from private.request_push_targets(p_asker_id, p_user_id) $$;

revoke all on function
  private.request_push(), private.request_push_targets(uuid, uuid), public.request_push_targets(uuid, uuid)
  from public, anon, authenticated, service_role;
grant execute on function
  private.request_push_targets(uuid, uuid), public.request_push_targets(uuid, uuid)
  to service_role;
