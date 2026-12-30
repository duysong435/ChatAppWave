-- Who comes into a group reads all of it, not only what is sent from then on.
-- Those who are in one already do too.
--
-- `joined_seq` stays what it was: a message from before somebody came is
-- neither read nor unread by them, and is not pushed to them.

-- The number is still asked for: the policies and functions that call this give it.
create or replace function private.can_read(p_conversation_id uuid, p_seq bigint) returns boolean
language sql stable security definer set search_path = ''
as $$
  select private.is_member(p_conversation_id);
$$;

alter policy "members read messages since they joined" on public.messages
  rename to "members read messages";

-- As before, and what was sent before the caller came is found too.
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
    join public.profiles p on p.id = m.sender_id
    where m.sealed is not null and m.deleted_at is null and not m.is_event
      and (p_conversation_id is null or m.conversation_id = p_conversation_id)
      and private.fold(t.body) like
        '%' || replace(replace(replace(v_query, '\', '\\'), '%', '\%'), '_', '\_') || '%'
    order by m.seq desc
    limit 50;
end;
$$;
