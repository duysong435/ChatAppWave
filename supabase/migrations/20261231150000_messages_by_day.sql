-- The first message of a day is found without reading all those before it.
create index messages_day_idx on public.messages (conversation_id, created_at, seq);
