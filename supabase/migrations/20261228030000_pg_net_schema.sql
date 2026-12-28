-- pg_net belongs in `extensions`, not in the exposed schema `public`. It cannot
-- be moved, only made again; its functions are in `net` either way.
drop extension if exists pg_net;
create extension pg_net with schema extensions;
