-- How many pictures, files and voice messages a conversation has.

-- As the caller: only the messages they may read count.
create function public.files_summary(p_conversation_id uuid)
returns table (kind text, files bigint, bytes bigint)
language sql stable security invoker set search_path = ''
as $$
  select m.attachment ->> 'kind', count(*),
         sum((m.attachment ->> 'size')::numeric)::bigint
  from public.messages m
  where m.conversation_id = p_conversation_id and m.attachment is not null
  group by 1
$$;

revoke all on function public.files_summary(uuid) from public, anon, authenticated, service_role;
grant execute on function public.files_summary(uuid) to authenticated;
