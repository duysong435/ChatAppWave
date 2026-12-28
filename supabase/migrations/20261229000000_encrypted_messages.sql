-- The text of messages is encrypted where it is stored: in the table, its
-- backups, the write-ahead log and what Realtime sends. The key is in Vault,
-- so the server can still search and notify: this protects a copy of the
-- database, not against who runs the server. Files, their names, and the
-- names of people and groups are not covered.
--
-- `body` is what a message is written through: a trigger moves it, encrypted,
-- to `sealed` and leaves '' behind. It is read with `message_text`.

create extension if not exists pgcrypto with schema extensions;

-- WITHOUT THIS KEY EVERY MESSAGE IS LOST. A project's own backups restore it;
-- a dump taken to another project does not: take the key along.
do $$
begin
  if not exists (select 1 from vault.decrypted_secrets where name = 'message_key') then
    perform vault.create_secret(
      encode(extensions.gen_random_bytes(32), 'base64'), 'message_key',
      'Encrypts the text of messages. Losing it loses them all.'
    );
  end if;
end;
$$;

alter table public.messages add column sealed bytea;

-- Reading and writing --------------------------------------------------------

create function private.message_key() returns text
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_key text;
begin
  select decrypted_secret into v_key from vault.decrypted_secrets where name = 'message_key';
  if v_key is null then
    raise exception 'no message key in the vault';
  end if;
  return v_key;
end;
$$;

-- AES-256, with an integrity check. The key is random, so it is hashed once
-- (s2k-mode 1) and not slowed down as a password would be.
create function private.seal(p_text text) returns bytea
language sql volatile security definer set search_path = ''
as $$
  select extensions.pgp_sym_encrypt(
    p_text, private.message_key(),
    'cipher-algo=aes256, s2k-mode=1, s2k-digest-algo=sha256, compress-algo=0'
  )
$$;
create function private.unseal(p_sealed bytea) returns text
language sql stable security definer set search_path = ''
as $$
  select case when p_sealed is null then ''
              else extensions.pgp_sym_decrypt(p_sealed, private.message_key()) end
$$;

-- Takes an id, not a ciphertext: it opens only what the caller may read.
create function private.message_text(p_id uuid) returns text
language sql stable security definer set search_path = ''
as $$
  select private.unseal(m.sealed) from public.messages m
  where m.id = p_id and private.can_read(m.conversation_id, m.seq)
$$;
-- A column to the API: `select=body:message_text`.
create function public.message_text(p_message public.messages) returns text
language sql stable security invoker set search_path = ''
as $$ select private.message_text(p_message.id) $$;

-- The table ------------------------------------------------------------------

-- It holds words of every message, readable.
drop index public.messages_search_idx;

alter table public.messages drop constraint messages_content_check;

-- A client may name `body` only, never `sealed`.
create function private.seal_message() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  if new.deleted_at is not null then
    new.sealed := null;
  elsif new.body <> '' then
    if char_length(new.body) > 4000 or (new.attachment is null and new.body !~ '\S') then
      raise exception 'not a message' using errcode = '23514';
    end if;
    new.sealed := private.seal(new.body);
    new.body := '';
  end if;
  return new;
end;
$$;

-- The messages there are. No trigger runs: nothing changed for their readers.
alter table public.messages disable trigger user;
update public.messages set sealed = private.seal(body), body = '' where body <> '';
alter table public.messages enable trigger user;

create trigger seal_message before insert or update of body, deleted_at on public.messages
  for each row execute function private.seal_message();

-- As before, there are words or a file, and nothing once taken back.
alter table public.messages add constraint messages_content_check check (
  body = '' and case when deleted_at is null
    then attachment is not null or sealed is not null
    else attachment is null and sealed is null end
);

-- What read `body` ------------------------------------------------------------

-- As before, with the text opened.
create or replace function public.send_message(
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
  v_message.body := private.message_text(v_message.id);
  v_message.sealed := null;
  return v_message;
end;
$$;

create or replace function public.list_conversations()
returns table (
  id uuid, is_group boolean, title text, is_owner boolean, is_admin boolean, member_count bigint,
  peer_id uuid, peer_read_seq bigint, peer_avatar text,
  avatar_path text, description text, members_add boolean, members_write boolean,
  members_edit boolean, pinned_id uuid,
  last_body text, last_deleted boolean, last_event boolean, last_sender_id uuid,
  last_sender_name text, last_at timestamptz, unread bigint, muted boolean
)
language sql stable security invoker set search_path = ''
as $$
  select c.id, c.is_group,
         coalesce(c.title, peer.display_name, 'Tài khoản đã xóa'),
         mine.is_owner, mine.is_admin,
         (select count(*) from public.conversation_members m where m.conversation_id = c.id),
         peer.user_id, peer.last_read_seq, peer.avatar_path,
         c.avatar_path, c.description, c.members_add, c.members_write, c.members_edit, c.pinned_id,
         private.summary(private.message_text(last.id), last.attachment),
         last.deleted_at is not null, coalesce(last.is_event, false),
         last.sender_id, last.display_name,
         coalesce(last.created_at, greatest(c.created_at, mine.joined_at)) as at,
         (select count(*) from (
           select 1 from public.messages m
           where m.conversation_id = c.id and m.seq > mine.last_read_seq
             and m.sender_id <> mine.user_id and m.deleted_at is null and not m.is_event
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
    select m.id, m.attachment, m.deleted_at, m.is_event, m.sender_id, m.created_at, p.display_name
    from public.messages m join public.profiles p on p.id = m.sender_id
    where m.conversation_id = c.id
    order by m.seq desc limit 1
  ) last on true
  where mine.user_id = (select auth.uid())
  order by at desc;
$$;

create or replace function private.push_targets(p_message_id uuid)
returns table (token text, conversation_id uuid, title text, body text)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.id,
         coalesce(c.title, p.display_name),
         case when c.is_group then p.display_name || ': ' else '' end
           || left(private.summary(private.unseal(m.sealed), m.attachment), 300)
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

-- As before, but every message the caller may read is opened, newest first,
-- until 50 match: an index would hold their words.
create or replace function private.search_messages(p_query text, p_conversation_id uuid)
returns table (
  id uuid, seq bigint, conversation_id uuid, sender_id uuid, sender_name text,
  body text, created_at timestamptz
)
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_query text := private.fold(trim(p_query));
  v_key text := private.message_key();
begin
  if char_length(v_query) not between 2 and 100 then
    return;
  end if;
  return query
    select m.id, m.seq, m.conversation_id, m.sender_id, p.display_name, t.body, m.created_at
    from public.messages m
    cross join lateral (
      select extensions.pgp_sym_decrypt(m.sealed, v_key) as body offset 0
    ) t
    join public.conversation_members mine
      on mine.conversation_id = m.conversation_id and mine.user_id = v_me
        and m.seq > mine.joined_seq
    join public.profiles p on p.id = m.sender_id
    where m.sealed is not null and m.deleted_at is null and not m.is_event
      and (p_conversation_id is null or m.conversation_id = p_conversation_id)
      and private.fold(t.body) like
        '%' || replace(replace(replace(v_query, '\', '\\'), '%', '\%'), '_', '\_') || '%'
    order by m.seq desc
    limit 50;
end;
$$;

-- Access ---------------------------------------------------------------------

revoke all on function
  private.message_key(), private.seal(text), private.unseal(bytea), private.message_text(uuid),
  private.seal_message(), public.message_text(public.messages)
  from public, anon, authenticated, service_role;
grant execute on function private.message_text(uuid), public.message_text(public.messages) to authenticated;
