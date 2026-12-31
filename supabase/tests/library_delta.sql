-- Run only against an isolated PostgreSQL database with the Supabase roles.
\set ON_ERROR_STOP on
begin;
create schema auth;
create function auth.uid() returns uuid language sql stable as $$
  select current_setting('fixture.uid')::uuid
$$;
create table auth.users(id uuid primary key);
create table public.tracks(id uuid primary key,user_id uuid,yt_id text,title text,artist text,
  album text,duration_seconds int,cover_url text,metadata_edited boolean default false,created_at timestamptz default now());
create table public.playlists(id uuid primary key,user_id uuid,name text,sort_key bigint,
  is_favorites boolean,cover_url text,created_at timestamptz default now());
create table public.playlist_tracks(playlist_id uuid references public.playlists on delete cascade,
  track_id uuid references public.tracks on delete cascade,position int);
alter table public.tracks add column source text default 'youtube',add column file_path text default 'private';
alter table public.playlists add column is_offline boolean default false,add column visibility text default 'private',
  add column source_playlist_id uuid,add column source_owner_id uuid,add column updated_at timestamptz default now();
grant usage on schema auth to authenticated;
grant select on public.tracks,public.playlists,public.playlist_tracks to authenticated;
\ir ../migrations/20261231010000_library_delta.sql
\ir ../migrations/20261231020000_library_delta_web.sql
set fixture.uid='11111111-1111-4111-8111-111111111111';
insert into auth.users values(auth.uid()),('22222222-2222-4222-8222-222222222222');
insert into tracks(id,user_id,title) select gen_random_uuid(),auth.uid(),'fixture' from generate_series(1,1014);
insert into tracks(id,user_id,title) values(gen_random_uuid(),'22222222-2222-4222-8222-222222222222','private');
insert into playlists(id,user_id,name) values(gen_random_uuid(),auth.uid(),'list');
insert into playlist_tracks select p.id,t.id,0 from playlists p,tracks t where t.user_id=auth.uid() limit 1;
set local role authenticated;
do $$
declare a jsonb:=library_delta(); b jsonb;
begin
  assert jsonb_array_length(a->'songs')=1014 and jsonb_array_length(a->'lists')=1;
  assert not a::text like '%private%';
  assert not ((a->'songs'->0) ? 'created_at');
  assert library_delta_web()->'songs'->0->>'source'='youtube';
  assert not ((library_delta_web()->'songs'->0) ? 'file_path');
  assert library_delta_web()->'lists'->0->>'visibility'='private';
  assert library_delta_web((a->>'rev')::bigint)->'songs'='[]';
  b:=library_delta((a->>'rev')::bigint);
  assert b->'songs'='[]' and b->'lists'='[]' and b->'ordering'='null';
  perform set_config('fixture.rev',a->>'rev',true);
end $$;
reset role;
delete from tracks where id in (select track_id from playlist_tracks);
insert into tracks(id,user_id,title) values(gen_random_uuid(),auth.uid(),'new');
set local role authenticated;
do $$
declare d jsonb:=library_delta(current_setting('fixture.rev')::bigint);
begin
  assert jsonb_array_length(d->'replace')=2;
  assert jsonb_array_length(d->'songs')=1 and d->'songs'->0->>'title'='new';
  assert d->'lists'->0->'tracks'='[]';
  assert (library_delta(99999999)->>'reset')::boolean;
end $$;
reset role;
update playlists set name='renamed';
set local role authenticated;
do $$
declare n bigint:=(library_delta()->>'rev')::bigint; d jsonb:=library_delta(n-1);
begin
  assert n=current_setting('fixture.rev')::bigint+4;
  assert jsonb_array_length(d->'lists')=1 and d->'lists'->0->>'name'='renamed';
  assert d->'songs'='[]' and d->'replace'='[]';
  perform set_config('fixture.uid','22222222-2222-4222-8222-222222222222',true);
  assert jsonb_array_length(library_delta()->'songs')=1;
  assert jsonb_array_length(library_delta_web()->'songs')=1;
  assert library_delta()->'lists'='[]';
  assert (select count(*) from library_clock)=1;
  assert (select count(*) from library_dirty)=1;
end $$;
rollback;
