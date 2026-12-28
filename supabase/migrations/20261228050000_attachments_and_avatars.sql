-- Pictures, files and voice messages, and people's pictures.

-- Attachments ----------------------------------------------------------------

-- {"kind", "path", "name", "size", "mime"} and, where known, "width", "height"
-- and "duration" (seconds). Its bytes are in the bucket `chat-media` at
-- "<conversation>/<message>". A reader trusts these types, so a message with
-- others is refused.
alter table public.messages
  add column attachment jsonb,
  drop constraint messages_check,
  add constraint messages_content_check check (
    case when deleted_at is null
      then char_length(body) <= 4000 and (attachment is not null or body ~ '\S')
      else body = '' and attachment is null end
  ),
  add constraint messages_attachment_check check (
    attachment is null or coalesce(
      jsonb_typeof(attachment) = 'object'
      and pg_column_size(attachment) <= 2000
      and attachment ->> 'kind' in ('image', 'file', 'voice')
      and attachment ->> 'path' = conversation_id::text || '/' || id::text
      and jsonb_typeof(attachment -> 'name') = 'string'
      and char_length(attachment ->> 'name') between 1 and 255
      and jsonb_typeof(attachment -> 'mime') = 'string'
      and jsonb_typeof(attachment -> 'size') = 'number'
      and coalesce(jsonb_typeof(attachment -> 'width'), 'number') = 'number'
      and coalesce(jsonb_typeof(attachment -> 'height'), 'number') = 'number'
      and coalesce(jsonb_typeof(attachment -> 'duration'), 'number') = 'number',
      false)
  );
grant insert (attachment) on public.messages to authenticated;

-- As before, with the attachment.
drop function public.send_message(uuid, uuid, text, uuid);
create function public.send_message(
  p_id uuid, p_conversation_id uuid, p_body text, p_reply_to uuid default null,
  p_attachment jsonb default null
) returns public.messages
language plpgsql security invoker set search_path = ''
as $$
declare
  v_message public.messages;
begin
  insert into public.messages (id, conversation_id, body, reply_to, attachment)
    values (p_id, p_conversation_id, p_body, (
      select m.id from public.messages m
      where m.id = p_reply_to and m.conversation_id = p_conversation_id
    ), p_attachment)
    on conflict (id) do nothing;
  select * into v_message from public.messages
    where id = p_id
      and sender_id = (select auth.uid())
      and conversation_id = p_conversation_id;
  if v_message.id is null then
    raise exception 'message id already used' using errcode = '23505';
  end if;
  return v_message;
end;
$$;

create or replace function private.recall_message(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  update public.messages
    set body = '', attachment = null, reactions = '{}', deleted_at = now(), changed_at = now()
    where id = p_id and sender_id = private.me() and deleted_at is null
      and private.is_member(conversation_id);
  if not found then
    raise exception 'no such message' using errcode = 'CW005';
  end if;
end;
$$;

-- What a list or a notification says of a message.
create function private.summary(p_body text, p_attachment jsonb) returns text
language sql immutable set search_path = ''
as $$
  select case
    when p_attachment is null then p_body
    else case p_attachment ->> 'kind'
           when 'image' then '📷 ' || coalesce(nullif(p_body, ''), 'Ảnh')
           when 'voice' then '🎤 Tin thoại'
           else '📎 ' || (p_attachment ->> 'name') end
    end
$$;

-- Files ----------------------------------------------------------------------

insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types) values
  ('chat-media', 'chat-media', false, 26214400, null),
  -- Pictures of people are for every user; their addresses cannot be guessed.
  ('avatars', 'avatars', true, 2097152, array['image/jpeg', 'image/png', 'image/webp'])
on conflict (id) do nothing;

-- Ids in a path; null for anything else, instead of an error.
create function private.path_id(p_name text, p_part integer) returns uuid
language sql immutable set search_path = ''
as $$
  select case
    when p_name ~ '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$'
    then split_part(p_name, '/', p_part)::uuid end
$$;

-- Whether the caller may read the message a file belongs to.
create function private.can_read_file(p_name text) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from public.messages m
    where m.id = private.path_id(p_name, 2)
      and m.conversation_id = private.path_id(p_name, 1)
      and m.attachment is not null
      and private.can_read(m.conversation_id, m.seq)
  );
$$;

create policy "members add files to their conversations" on storage.objects
  for insert to authenticated
  with check (bucket_id = 'chat-media' and private.can_send(private.path_id(name, 1)));
create policy "readers of a message read its file" on storage.objects
  for select to authenticated
  using (bucket_id = 'chat-media' and private.can_read_file(name));
create policy "users add their own pictures" on storage.objects
  for insert to authenticated
  with check (bucket_id = 'avatars' and private.path_id(name, 1) = (select auth.uid()));
create policy "users see their own files" on storage.objects
  for select to authenticated
  using (bucket_id in ('chat-media', 'avatars') and owner_id = (select auth.uid())::text);
create policy "users delete their own files" on storage.objects
  for delete to authenticated
  using (bucket_id in ('chat-media', 'avatars') and owner_id = (select auth.uid())::text);

-- The caller's files, for the app to delete before the account.
create function public.my_files() returns table (bucket text, path text)
language sql stable security invoker set search_path = ''
as $$
  select o.bucket_id, o.name from storage.objects o
  where o.bucket_id in ('chat-media', 'avatars') and o.owner_id = (select auth.uid())::text
  order by 1, 2 limit 500
$$;

-- Pictures of people ---------------------------------------------------------

alter table public.profiles
  add column avatar_path text,
  add constraint profiles_avatar_check
    check (avatar_path is null or coalesce(private.path_id(avatar_path, 1) = id, false));
grant update (avatar_path) on public.profiles to authenticated;

-- A new name or picture: tells the user's friends and conversations.
create function private.profile_changed() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.bump(array(
    select new.id
    union
    select case when f.low_id = new.id then f.high_id else f.low_id end
    from public.friendships f where new.id in (f.low_id, f.high_id)
    union
    select o.user_id from public.conversation_members m
    join public.conversation_members o on o.conversation_id = m.conversation_id
    where m.user_id = new.id
  ));
  return null;
end;
$$;
create trigger profile_changed after update of display_name, avatar_path on public.profiles
  for each row when (
    old.display_name is distinct from new.display_name
    or old.avatar_path is distinct from new.avatar_path
  ) execute function private.profile_changed();

-- Lists ----------------------------------------------------------------------

drop function public.list_people();
create function public.list_people()
returns table (id uuid, username text, display_name text, avatar_path text, state text)
language sql stable security invoker set search_path = ''
as $$
  select p.id, p.username, p.display_name, p.avatar_path,
         case when f.accepted then 'friend'
              when f.requested_by = p.id then 'incoming'
              else 'outgoing' end
  from public.friendships f
  join public.profiles p
    on p.id = case when f.low_id = (select auth.uid()) then f.high_id else f.low_id end
  where (select auth.uid()) in (f.low_id, f.high_id)
  union all
  select p.id, p.username, p.display_name, p.avatar_path, 'blocked'
  from public.blocks b join public.profiles p on p.id = b.blocked_id
  where b.blocker_id = (select auth.uid())
  order by 3, 2;
$$;

-- As before, with attachments in `last_body` and `peer_avatar`.
drop function public.list_conversations();
create function public.list_conversations()
returns table (
  id uuid, is_group boolean, title text, is_owner boolean, member_count bigint,
  peer_id uuid, peer_read_seq bigint, peer_avatar text,
  last_body text, last_deleted boolean, last_sender_id uuid, last_sender_name text,
  last_at timestamptz, unread bigint, muted boolean
)
language sql stable security invoker set search_path = ''
as $$
  select c.id, c.is_group,
         coalesce(c.title, peer.display_name, 'Tài khoản đã xóa'),
         mine.is_owner,
         (select count(*) from public.conversation_members m where m.conversation_id = c.id),
         peer.user_id, peer.last_read_seq, peer.avatar_path,
         private.summary(last.body, last.attachment),
         last.deleted_at is not null, last.sender_id, last.display_name,
         coalesce(last.created_at, greatest(c.created_at, mine.joined_at)),
         (select count(*) from (
           select 1 from public.messages m
           where m.conversation_id = c.id and m.seq > mine.last_read_seq
             and m.sender_id <> mine.user_id and m.deleted_at is null
           limit 100
         ) unread),
         exists (
           select 1 from public.muted_conversations u
           where u.conversation_id = c.id and u.user_id = mine.user_id
         )
  from public.conversation_members mine
  join public.conversations c on c.id = mine.conversation_id
  left join lateral (
    select o.user_id, o.last_read_seq, p.display_name, p.avatar_path
    from public.conversation_members o join public.profiles p on p.id = o.user_id
    where o.conversation_id = c.id and o.user_id <> mine.user_id
    limit 1
  ) peer on not c.is_group
  left join lateral (
    select m.body, m.attachment, m.deleted_at, m.sender_id, m.created_at, p.display_name
    from public.messages m join public.profiles p on p.id = m.sender_id
    where m.conversation_id = c.id
    order by m.seq desc limit 1
  ) last on true
  where mine.user_id = (select auth.uid())
  order by 13 desc;
$$;

-- As before, with attachments in `body`.
create or replace function private.push_targets(p_message_id uuid)
returns table (token text, conversation_id uuid, title text, body text)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.id,
         coalesce(c.title, p.display_name),
         case when c.is_group then p.display_name || ': ' else '' end
           || left(private.summary(m.body, m.attachment), 300)
  from public.messages m
  join public.conversations c on c.id = m.conversation_id
  join public.profiles p on p.id = m.sender_id
  join public.conversation_members r
    on r.conversation_id = c.id and r.user_id <> m.sender_id
      and m.seq > r.joined_seq and m.seq > r.last_read_seq
  join private.push_devices d on d.user_id = r.user_id
  where m.id = p_message_id and m.deleted_at is null
    and not exists (
      select 1 from public.blocks b
      where b.blocker_id = r.user_id and b.blocked_id = m.sender_id
    )
    and not exists (
      select 1 from public.muted_conversations u
      where u.conversation_id = c.id and u.user_id = r.user_id
    );
$$;

-- Access ---------------------------------------------------------------------

revoke all on function
  private.summary(text, jsonb), private.path_id(text, integer), private.can_read_file(text),
  private.profile_changed(),
  public.send_message(uuid, uuid, text, uuid, jsonb), public.my_files(),
  public.list_people(), public.list_conversations()
  from public, anon, authenticated;
grant execute on function
  private.summary(text, jsonb), private.path_id(text, integer), private.can_read_file(text),
  public.send_message(uuid, uuid, text, uuid, jsonb), public.my_files(),
  public.list_people(), public.list_conversations()
  to authenticated;
