-- Labels for chats, and marking a chat as unread. Both are the user's own:
-- nobody else learns of them.
--
-- Error the app explains: CW028 too many labels.

create table private.chat_labels (
  id uuid primary key,
  user_id uuid not null references public.profiles (id) on delete cascade,
  name text not null check (char_length(name) between 1 and 20),
  color smallint not null check (color between 0 and 6),
  created_at timestamptz not null default now(),
  unique (id, user_id)
);
create unique index chat_labels_name_idx on private.chat_labels (user_id, lower(name));

create table private.labelled_chats (
  label_id uuid not null,
  conversation_id uuid not null,
  user_id uuid not null,
  primary key (label_id, conversation_id),
  foreign key (label_id, user_id) references private.chat_labels (id, user_id) on delete cascade,
  -- Whoever leaves a group takes its labels off.
  foreign key (conversation_id, user_id)
    references public.conversation_members (conversation_id, user_id) on delete cascade
);
create index labelled_chats_member_idx on private.labelled_chats (conversation_id, user_id);

create table private.unread_marks (
  conversation_id uuid not null,
  user_id uuid not null,
  primary key (conversation_id, user_id),
  foreign key (conversation_id, user_id)
    references public.conversation_members (conversation_id, user_id) on delete cascade
);
create index unread_marks_user_idx on private.unread_marks (user_id);

alter table private.chat_labels enable row level security;
alter table private.labelled_chats enable row level security;
alter table private.unread_marks enable row level security;
revoke all on private.chat_labels, private.labelled_chats, private.unread_marks
  from public, anon, authenticated, service_role;

-- Reading new messages, also in an app that knows no marks, takes the mark off.
create function private.unmark_read() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  delete from private.unread_marks
    where conversation_id = new.conversation_id and user_id = new.user_id;
  return null;
end;
$$;
create trigger unmark_read after update of last_read_seq on public.conversation_members
  for each row when (old.last_read_seq < new.last_read_seq)
  execute function private.unmark_read();

create function private.my_chat_marks() returns jsonb
language sql stable security definer set search_path = ''
as $$
  select jsonb_build_object(
    'labels', coalesce((
      select jsonb_agg(jsonb_build_object(
        'id', l.id, 'name', l.name, 'color', l.color,
        'chats', coalesce((
          select jsonb_agg(c.conversation_id) from private.labelled_chats c where c.label_id = l.id
        ), '[]'::jsonb)
      ) order by l.created_at, l.id)
      from private.chat_labels l where l.user_id = auth.uid()
    ), '[]'::jsonb),
    'unread', coalesce((
      select jsonb_agg(u.conversation_id) from private.unread_marks u where u.user_id = auth.uid()
    ), '[]'::jsonb)
  );
$$;

-- Makes a label or changes it, with the chats that are to have it. Those the
-- caller is not in are left out.
create function private.save_label(p_id uuid, p_name text, p_color integer, p_conversations uuid[])
returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  -- One at a time, so that the count holds.
  perform 1 from public.profiles where id = v_me for update;
  update private.chat_labels set name = trim(p_name), color = p_color
    where id = p_id and user_id = v_me;
  if not found then
    if (select count(*) from private.chat_labels where user_id = v_me) >= 20 then
      raise exception 'too many labels' using errcode = 'CW028';
    end if;
    insert into private.chat_labels (id, user_id, name, color)
      values (p_id, v_me, trim(p_name), p_color);
  end if;
  delete from private.labelled_chats
    where label_id = p_id and conversation_id <> all (coalesce(p_conversations, '{}'));
  insert into private.labelled_chats (label_id, conversation_id, user_id)
    select p_id, m.conversation_id, v_me from public.conversation_members m
    where m.user_id = v_me and m.conversation_id = any (p_conversations)
    on conflict do nothing;
  perform private.bump(array[v_me]);
end;
$$;

create function private.delete_label(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  delete from private.chat_labels where id = p_id and user_id = v_me;
  perform private.bump(array[v_me]);
end;
$$;

-- Puts one label on a chat, or takes it off.
create function private.label_chat(p_id uuid, p_conversation_id uuid, p_on boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not private.is_member(p_conversation_id)
    or not exists (select 1 from private.chat_labels where id = p_id and user_id = v_me) then
    raise exception 'no such label or chat' using errcode = 'CW005';
  end if;
  if p_on then
    insert into private.labelled_chats (label_id, conversation_id, user_id)
      values (p_id, p_conversation_id, v_me) on conflict do nothing;
  else
    delete from private.labelled_chats where label_id = p_id and conversation_id = p_conversation_id;
  end if;
  perform private.bump(array[v_me]);
end;
$$;

create function private.mark_unread(p_conversation_id uuid, p_unread boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not private.is_member(p_conversation_id) then
    raise exception 'no such conversation' using errcode = 'CW005';
  end if;
  if p_unread then
    insert into private.unread_marks (conversation_id, user_id)
      values (p_conversation_id, v_me) on conflict do nothing;
  else
    delete from private.unread_marks where conversation_id = p_conversation_id and user_id = v_me;
  end if;
  perform private.bump(array[v_me]);
end;
$$;

-- The API --------------------------------------------------------------------

create function public.my_chat_marks() returns jsonb
language sql stable security invoker set search_path = ''
as $$ select private.my_chat_marks() $$;

create function public.save_label(p_id uuid, p_name text, p_color integer, p_conversations uuid[])
returns void
language sql security invoker set search_path = ''
as $$ select private.save_label(p_id, p_name, p_color, p_conversations) $$;

create function public.delete_label(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.delete_label(p_id) $$;

create function public.label_chat(p_id uuid, p_conversation_id uuid, p_on boolean) returns void
language sql security invoker set search_path = ''
as $$ select private.label_chat(p_id, p_conversation_id, p_on) $$;

create function public.mark_unread(p_conversation_id uuid, p_unread boolean) returns void
language sql security invoker set search_path = ''
as $$ select private.mark_unread(p_conversation_id, p_unread) $$;

revoke all on function
  private.unmark_read(), private.my_chat_marks(),
  private.save_label(uuid, text, integer, uuid[]), private.delete_label(uuid),
  private.label_chat(uuid, uuid, boolean), private.mark_unread(uuid, boolean),
  public.my_chat_marks(), public.save_label(uuid, text, integer, uuid[]), public.delete_label(uuid),
  public.label_chat(uuid, uuid, boolean), public.mark_unread(uuid, boolean)
  from public, anon, authenticated, service_role;
grant execute on function
  private.my_chat_marks(),
  private.save_label(uuid, text, integer, uuid[]), private.delete_label(uuid),
  private.label_chat(uuid, uuid, boolean), private.mark_unread(uuid, boolean),
  public.my_chat_marks(), public.save_label(uuid, text, integer, uuid[]), public.delete_label(uuid),
  public.label_chat(uuid, uuid, boolean), public.mark_unread(uuid, boolean)
  to authenticated;
