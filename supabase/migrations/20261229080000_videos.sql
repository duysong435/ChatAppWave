-- Videos are files whose type says so and that have a size in pixels: apps
-- that do not know them show a file. Lists and notifications name them.

create or replace function private.summary(p_body text, p_attachment jsonb) returns text
language sql immutable set search_path = ''
as $$
  select case
    when p_attachment is null then p_body
    else case p_attachment ->> 'kind'
           when 'image' then '📷 ' || coalesce(nullif(p_body, ''), 'Ảnh')
           when 'voice' then '🎤 Tin thoại'
           else case when p_attachment ->> 'mime' like 'video/%' and p_attachment ? 'width' then '🎬 Video'
                  else '📎 ' || (p_attachment ->> 'name') end end
    end
$$;
