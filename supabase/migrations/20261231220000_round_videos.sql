-- Round videos are videos known by their name, as stickers are pictures known by
-- theirs: an app from before them shows an ordinary video. The lists and the
-- notifications call them what they are.
create or replace function private.summary(p_body text, p_attachment jsonb) returns text
language sql immutable set search_path = ''
as $$
  select case
    when p_attachment is null then p_body
    else case p_attachment ->> 'kind'
           when 'image' then
             case when p_attachment ->> 'name' = 'wave-sticker.png' then 'Sticker'
                  else '📷 ' || coalesce(nullif(p_body, ''), 'Ảnh') end
           when 'voice' then '🎤 Tin thoại'
           else case when p_attachment ->> 'mime' like 'video/%' and p_attachment ? 'width'
                       then case when p_attachment ->> 'name' like 'wave-round.%' then '🎬 Video tròn'
                                 else '🎬 Video' end
                  else '📎 ' || (p_attachment ->> 'name') end end
    end
$$;
