alter table public.playlists
  add column is_favorites boolean not null default false;

-- Older clients used the name as the only identifier. Leave visible playlists
-- and copies alone. Keep the oldest candidate, including any custom carátula.
with canonical as (
  select distinct on (user_id) id
  from public.playlists
  where name = 'Favoritas' and visibility = 'private'
    and source_playlist_id is null and source_owner_id is null
  order by user_id, created_at, id
)
update public.playlists p set is_favorites = true
from canonical c where p.id = c.id;

-- Merge only uncustomized duplicates. Keep the canonical order, then append
-- each missing track once, following the order of the old playlists.
with duplicate_tracks as (
  select distinct on (f.id, pt.track_id)
    f.id as playlist_id, pt.track_id, p.created_at, p.id as duplicate_id, pt.position
  from public.playlists f
  join public.playlists p on p.user_id = f.user_id and p.id <> f.id
  join public.playlist_tracks pt on pt.playlist_id = p.id
  where f.is_favorites and p.name = 'Favoritas' and p.visibility = 'private'
    and p.source_playlist_id is null and p.source_owner_id is null
    and p.cover_url is null and not p.is_offline
    and not exists (
      select 1 from public.playlist_tracks cur
      where cur.playlist_id = f.id and cur.track_id = pt.track_id
    )
  order by f.id, pt.track_id, p.created_at, p.id, pt.position
)
insert into public.playlist_tracks (playlist_id, track_id, position)
select d.playlist_id, d.track_id,
  coalesce((select max(position) from public.playlist_tracks
            where playlist_id = d.playlist_id), -1)
  + row_number() over (partition by d.playlist_id
                      order by d.created_at, d.duplicate_id, d.position, d.track_id)
from duplicate_tracks d;

delete from public.playlists p using public.playlists f
where f.is_favorites and p.user_id = f.user_id and p.id <> f.id
  and p.name = 'Favoritas' and p.visibility = 'private'
  and p.source_playlist_id is null and p.source_owner_id is null
  and p.cover_url is null and not p.is_offline;

create unique index idx_playlists_favorites_owner
  on public.playlists (user_id) where is_favorites;

create function public.ensure_favorites()
returns jsonb
language plpgsql
security invoker
set search_path = ''
as $$
declare
  owner_id uuid := auth.uid();
  favorite public.playlists;
begin
  if owner_id is null then
    raise exception 'Authentication required' using errcode = '42501';
  end if;

  insert into public.playlists (user_id, name, is_favorites)
  values (owner_id, 'Favoritas', true)
  on conflict (user_id) where is_favorites do nothing;

  select * into strict favorite from public.playlists
  where user_id = owner_id and is_favorites;
  return to_jsonb(favorite);
end;
$$;

-- The client materializes the recipient's tracks first. Commit the playlist
-- and its memberships together and serialize concurrent saves for that owner.
create function public.save_playlist_snapshot(
  p_name text, p_cover_url text, p_source_playlist_id uuid, p_source_owner_id uuid,
  p_existing_id uuid, p_legacy_share_id uuid, p_track_ids uuid[]
)
returns jsonb
language plpgsql
security invoker
set search_path = ''
as $$
declare
  owner_id uuid := auth.uid();
  copy public.playlists;
  track_ids uuid[];
  offset_position integer;
  added integer;
begin
  if owner_id is null then
    raise exception 'Authentication required' using errcode = '42501';
  end if;

  select array_agg(t.id order by requested.first_position) into track_ids
  from (
    select id, min(ordinality) as first_position
    from unnest(p_track_ids) with ordinality as input(id, ordinality)
    group by id
  ) requested
  join public.tracks t on t.id = requested.id and t.user_id = owner_id;

  if track_ids is null then
    raise exception 'No tracks owned by the recipient' using errcode = '22023';
  end if;

  perform pg_advisory_xact_lock(hashtextextended('playlist_snapshot:' || owner_id::text, 0));

  select p.* into copy
  from public.playlists p
  where p.user_id = owner_id and not p.is_favorites and (
    p.id = coalesce(p_existing_id, p_legacy_share_id)
    or (p.source_playlist_id = p_source_playlist_id and p.source_owner_id = p_source_owner_id)
  )
  order by (p.id = coalesce(p_existing_id, p_legacy_share_id)) desc nulls last,
    p.created_at, p.id
  limit 1 for update;

  if not found then
    insert into public.playlists (id, user_id, name, cover_url, source_playlist_id, source_owner_id)
    values (coalesce(p_legacy_share_id, gen_random_uuid()), owner_id, p_name, p_cover_url,
            p_source_playlist_id, p_source_owner_id)
    returning * into copy;
  elsif copy.cover_url is null and p_cover_url is not null then
    update public.playlists set cover_url = p_cover_url where id = copy.id
    returning * into copy;
  end if;

  select coalesce(max(position), -1) into offset_position
  from public.playlist_tracks where playlist_id = copy.id;

  insert into public.playlist_tracks (playlist_id, track_id, position)
  select copy.id, t.id, offset_position + row_number() over (order by t.ordinality)
  from unnest(track_ids) with ordinality as t(id, ordinality)
  where not exists (
    select 1 from public.playlist_tracks pt where pt.playlist_id = copy.id and pt.track_id = t.id
  )
  on conflict (playlist_id, track_id) do nothing;
  get diagnostics added = row_count;

  return jsonb_build_object(
    'playlist', to_jsonb(copy),
    'added', added,
    'track_ids', (select jsonb_agg(track_id order by position, track_id)
                  from public.playlist_tracks where playlist_id = copy.id)
  );
end;
$$;

revoke execute on function public.ensure_favorites() from public, anon;
grant execute on function public.ensure_favorites() to authenticated;
revoke execute on function public.save_playlist_snapshot(text, text, uuid, uuid, uuid, uuid, uuid[]) from public, anon;
grant execute on function public.save_playlist_snapshot(text, text, uuid, uuid, uuid, uuid, uuid[]) to authenticated;
