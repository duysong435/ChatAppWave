-- What people say of themselves on their pages: a few words, and a cover.
--
-- As names and pictures, every signed-in user sees them. The cover is a file
-- in `avatars` at "<user>/<any id>": the policies on that bucket allow it.

alter table public.profiles
  add column bio text not null default ''
    constraint profiles_bio_check check (char_length(bio) <= 150),
  add column cover_path text
    constraint profiles_cover_check
      check (cover_path is null or coalesce(private.path_id(cover_path, 1) = id, false));

-- `profiles` may be read as a whole; who may change which row is the policy
-- "users rename themselves".
grant update (bio, cover_path) on public.profiles to authenticated;
