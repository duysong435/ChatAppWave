-- Words between "||" are covered in the app until the reader asks for them. A
-- message in one line, as lists and notifications tell it, covers them too.

create or replace function private.line(p_text text, p_attachment jsonb, p_poll jsonb) returns text
language sql immutable set search_path = ''
as $$
  select case when p_poll is null
              then regexp_replace(private.summary(p_text, p_attachment), '\|\|[^\s|][^\n]*?\|\|', '▒▒▒▒▒', 'g')
              else '📊 ' || split_part(p_text, E'\n', 1) end
$$;
