-- Polls with an end, polls that do not say who chose what, and quizzes with one
-- right option.
--
-- messages.poll gets {"until", "hidden", "quiz"}: seconds since 1970, whether
-- nobody learns who chose what, and whether one option is right. Apps that do
-- not know them show an ordinary poll, and the server keeps the rules.
--
-- New error the app explains: CW032 a quiz is answered once.

-- Who chose what in a poll that does not say so. messages.votes then holds the
-- choices alone, sorted, under numbers in place of the voters.
create table private.hidden_votes (
  message_id uuid not null references public.messages (id) on delete cascade,
  user_id uuid not null references public.profiles (id) on delete cascade,
  choices integer[] not null,
  primary key (message_id, user_id)
);
create index hidden_votes_user_idx on private.hidden_votes (user_id);

-- The right option of a quiz. Written before its message is there: the check
-- waits for the end of the transaction.
create table private.quiz_answers (
  message_id uuid primary key references public.messages (id) on delete cascade deferrable initially deferred,
  answer integer not null
);
alter table private.hidden_votes enable row level security;
alter table private.quiz_answers enable row level security;
revoke all on private.hidden_votes, private.quiz_answers from public, anon, authenticated, service_role;

-- As before, with an end, hidden voters and quizzes.
create or replace function private.seal_message() returns trigger
language plpgsql security definer set search_path = ''
as $$
declare
  v_lines text[];
  v_quiz boolean;
  v_answer integer;
begin
  if new.deleted_at is not null then
    new.sealed := null;
    new.poll := null;
    new.votes := '{}';
    new.mentions := '{}';
    delete from private.hidden_votes where message_id = new.id;
    delete from private.quiz_answers where message_id = new.id;
    return new;
  end if;
  if tg_op = 'INSERT' and new.poll is not null then
    v_lines := string_to_array(new.body, E'\n');
    if new.attachment is not null or coalesce(cardinality(v_lines), 0) not between 3 and 11
      or exists (select 1 from unnest(v_lines) l where l !~ '\S' or char_length(l) > 300) then
      raise exception 'not a poll' using errcode = '23514';
    end if;
    v_quiz := coalesce(new.poll -> 'quiz' = 'true'::jsonb, false);
    if v_quiz then
      v_answer := case when jsonb_typeof(new.poll -> 'answer') = 'number' then (new.poll ->> 'answer')::numeric::integer end;
      if v_answer is null or v_answer not between 0 and cardinality(v_lines) - 2 then
        raise exception 'no right option' using errcode = '23514';
      end if;
      -- There already when a message is sent twice.
      insert into private.quiz_answers values (new.id, v_answer) on conflict (message_id) do nothing;
    end if;
    new.poll := jsonb_build_object(
      'multiple', not v_quiz and coalesce(new.poll -> 'multiple' = 'true'::jsonb, false),
      'options', cardinality(v_lines) - 1, 'closed', false,
      'hidden', coalesce(new.poll -> 'hidden' = 'true'::jsonb, false), 'quiz', v_quiz,
      'until', case when jsonb_typeof(new.poll -> 'until') = 'number' then least(
        (new.poll ->> 'until')::numeric, extract(epoch from now() + interval '1 year')
      )::bigint end
    );
  end if;
  if new.body <> '' then
    if char_length(new.body) > 4000 or (new.attachment is null and new.body !~ '\S') then
      raise exception 'not a message' using errcode = '23514';
    end if;
    new.sealed := private.seal(new.body);
    new.body := '';
  end if;
  return new;
end;
$$;


create function private.poll_is_over(p_poll jsonb) returns boolean
language sql stable set search_path = ''
as $$
  select p_poll -> 'closed' = 'true'::jsonb
    or coalesce((p_poll ->> 'until')::bigint <= extract(epoch from now()), false);
$$;

-- As before, with an end, hidden voters and quizzes.
create or replace function private.vote(p_id uuid, p_choices integer[]) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_poll jsonb;
  v_votes jsonb;
  v_choices integer[] := array(select distinct c from unnest(p_choices) c order by c);
begin
  select poll, votes into v_poll, v_votes from public.messages
    where id = p_id and poll is not null and deleted_at is null
      and (expires_at is null or expires_at > now())
      and private.can_read(conversation_id, seq) and private.can_take_part(conversation_id)
    for update;
  if v_poll is null or private.poll_is_over(v_poll) then
    raise exception 'no such poll' using errcode = 'CW005';
  end if;
  if (cardinality(v_choices) > 1 and v_poll -> 'multiple' <> 'true'::jsonb)
    or exists (
      select 1 from unnest(v_choices) c
      where c is null or c < 0 or c >= (v_poll ->> 'options')::integer
    ) then
    raise exception 'no such choice' using errcode = '22023';
  end if;
  if v_poll -> 'quiz' = 'true'::jsonb and (
    v_votes ? v_me::text
    or exists (select 1 from private.hidden_votes h where h.message_id = p_id and h.user_id = v_me)
  ) then
    raise exception 'answered already' using errcode = 'CW032';
  end if;
  if v_poll -> 'hidden' = 'true'::jsonb then
    if cardinality(v_choices) = 0 then
      delete from private.hidden_votes where message_id = p_id and user_id = v_me;
    else
      insert into private.hidden_votes values (p_id, v_me, v_choices)
        on conflict (message_id, user_id) do update set choices = excluded.choices;
    end if;
    -- Numbered by what was chosen, so that a number says nothing of who.
    select coalesce(jsonb_object_agg(n::text, to_jsonb(choices)), '{}') into v_votes from (
      select row_number() over (order by h.choices) n, h.choices
      from private.hidden_votes h where h.message_id = p_id
    ) counted;
  elsif cardinality(v_choices) = 0 then
    v_votes := v_votes - v_me::text;
  else
    v_votes := v_votes || jsonb_build_object(v_me, to_jsonb(v_choices));
  end if;
  update public.messages set votes = v_votes, changed_at = now() where id = p_id;
end;
$$;

-- What the caller chose in a poll that does not say who chose what.
create function private.my_choices(p_id uuid) returns integer[]
language sql stable security definer set search_path = ''
as $$
  select choices from private.hidden_votes where message_id = p_id and user_id = auth.uid();
$$;

-- The right option of a quiz: for its sender, for those who answered, and for
-- all when it is over.
create function private.quiz_answer(p_id uuid) returns integer
language sql stable security definer set search_path = ''
as $$
  select a.answer from private.quiz_answers a join public.messages m on m.id = a.message_id
  where a.message_id = p_id and m.poll -> 'quiz' = 'true'::jsonb
    and private.can_read(m.conversation_id, m.seq)
    and (
      m.sender_id = auth.uid() or private.poll_is_over(m.poll) or m.votes ? auth.uid()::text
      or exists (select 1 from private.hidden_votes h where h.message_id = p_id and h.user_id = auth.uid())
    );
$$;

-- Columns to the API: `select=picked:my_choices,answer:quiz_answer`.
create function public.my_choices(p_message public.messages) returns integer[]
language sql stable security invoker set search_path = ''
as $$ select case when p_message.poll is not null then private.my_choices(p_message.id) end $$;
create function public.quiz_answer(p_message public.messages) returns integer
language sql stable security invoker set search_path = ''
as $$ select case when p_message.poll is not null then private.quiz_answer(p_message.id) end $$;

revoke all on function
  private.poll_is_over(jsonb), private.my_choices(uuid), private.quiz_answer(uuid),
  public.my_choices(public.messages), public.quiz_answer(public.messages)
  from public, anon, authenticated, service_role;
grant execute on function
  private.my_choices(uuid), private.quiz_answer(uuid),
  public.my_choices(public.messages), public.quiz_answer(public.messages) to authenticated;
