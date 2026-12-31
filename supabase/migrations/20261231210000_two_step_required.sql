-- PostgREST asks public.check_session (the migration before) ahead of every
-- request. If requests fail because of it, this takes it back at once:
--
--   alter role authenticator reset pgrst.db_pre_request;
--   notify pgrst, 'reload config';

alter role authenticator set pgrst.db_pre_request = 'public.check_session';
notify pgrst, 'reload config';
