-- Reporting a person, or a message of theirs, to who runs ChatWave. Nobody can
-- read reports through the API: they are for the SQL editor, as
--
--   select * from private.open_reports;
--   update private.reports set handled_at = now() where id = ...;
--
-- New error the app explains: CW016 too many reports today.

create table private.reports (
  id bigint generated always as identity primary key,
  created_at timestamptz not null default now(),
  reporter_id uuid references public.profiles (id) on delete set null,
  reported_id uuid references public.profiles (id) on delete set null,
  -- An account that is deleted leaves its name here.
  reported_name text not null,
  reason text not null check (reason in ('spam', 'harassment', 'sexual', 'violence', 'fraud', 'other')),
  note text not null default '' check (char_length(note) <= 500),
  conversation_id uuid,
  message_id uuid,
  -- The message as it was, sealed as it is: its sender may take it back.
  sealed bytea,
  attachment jsonb,
  handled_at timestamptz
);
create unique index reports_once_idx on private.reports (reporter_id, message_id) where message_id is not null;
create index reports_reporter_idx on private.reports (reporter_id, created_at);
create index reports_reported_idx on private.reports (reported_id);
create index reports_open_idx on private.reports (created_at) where handled_at is null;
alter table private.reports enable row level security;
revoke all on private.reports from public, anon, authenticated, service_role;

create view private.open_reports with (security_invoker = true) as
  select r.id, r.created_at, r.reason, r.note,
         p.username as reported, r.reported_id, r.reported_name,
         (select count(distinct o.reporter_id) from private.reports o where o.reported_id = r.reported_id) as reporters,
         w.username as reporter, private.unseal(r.sealed) as message, r.attachment, r.conversation_id, r.message_id
  from private.reports r
  left join public.profiles p on p.id = r.reported_id
  left join public.profiles w on w.id = r.reporter_id
  where r.handled_at is null
  order by r.created_at;
revoke all on private.open_reports from public, anon, authenticated, service_role;

-- With a message, it is its sender who is reported.
create function private.report(p_user_id uuid, p_message_id uuid, p_reason text, p_note text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_message public.messages;
  v_reported uuid := p_user_id;
begin
  if p_message_id is not null then
    select * into v_message from public.messages m
      where m.id = p_message_id and m.deleted_at is null and not m.is_event
        and private.can_read(m.conversation_id, m.seq);
    v_reported := v_message.sender_id;
  end if;
  if v_reported is null or v_reported = v_me
    or not exists (select 1 from public.profiles where id = v_reported) then
    raise exception 'nothing to report' using errcode = 'CW005';
  end if;
  -- One at a time, so that the count holds.
  perform pg_advisory_xact_lock(hashtextextended('report:' || v_me::text, 0));
  if (select count(*) from private.reports
      where reporter_id = v_me and created_at > now() - interval '1 day') >= 20 then
    raise exception 'too many reports today' using errcode = 'CW016';
  end if;
  insert into private.reports
      (reporter_id, reported_id, reported_name, reason, note, conversation_id, message_id, sealed, attachment)
    select v_me, p.id, p.display_name, p_reason, trim(coalesce(p_note, '')),
           v_message.conversation_id, v_message.id, v_message.sealed, v_message.attachment
    from public.profiles p where p.id = v_reported
    on conflict (reporter_id, message_id) where message_id is not null do nothing;
end;
$$;
create function public.report(
  p_user_id uuid default null, p_message_id uuid default null, p_reason text default 'other', p_note text default ''
) returns void
language sql security invoker set search_path = ''
as $$ select private.report(p_user_id, p_message_id, p_reason, p_note) $$;

revoke all on function private.report(uuid, uuid, text, text), public.report(uuid, uuid, text, text)
  from public, anon, authenticated, service_role;
grant execute on function private.report(uuid, uuid, text, text), public.report(uuid, uuid, text, text)
  to authenticated;

-- What was reported is not kept for ever.
select cron.schedule('forget-old-reports', '17 3 * * *',
  $$delete from private.reports where created_at < now() - interval '180 days'$$);
