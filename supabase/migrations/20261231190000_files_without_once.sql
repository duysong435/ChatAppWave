-- The number of pictures of a conversation leaves out those that are seen once,
-- as the list of them does.

create or replace function public.files_summary(p_conversation_id uuid)
returns table (kind text, files bigint, bytes bigint)
language sql stable security invoker set search_path = ''
as $$
  select m.attachment ->> 'kind', count(*),
         sum((m.attachment ->> 'size')::numeric)::bigint
  from public.messages m
  where m.conversation_id = p_conversation_id and m.attachment is not null
    and m.attachment ->> 'name' <> 'wave-sticker.png' and not m.once
  group by 1
$$;
