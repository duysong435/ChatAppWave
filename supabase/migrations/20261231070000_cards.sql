-- Places and people are sent as words and a link, which the app shows as a card.
-- In one line only the words are told. Otherwise as before.

create or replace function private.line(p_text text, p_attachment jsonb, p_poll jsonb) returns text
language sql immutable set search_path = ''
as $$
  select case when p_poll is not null then '📊 ' || split_part(p_text, E'\n', 1)
              when p_attachment is null
                and p_text ~ '^(📍 Vị trí\nhttps://www\.google\.com/maps/search/|👤 [^\n]+\nhttps://[^\s]+/join\?u=)\S+$'
                then split_part(p_text, E'\n', 1)
              else regexp_replace(private.summary(p_text, p_attachment), '\|\|[^\s|][^\n]*?\|\|', '▒▒▒▒▒', 'g') end
$$;
