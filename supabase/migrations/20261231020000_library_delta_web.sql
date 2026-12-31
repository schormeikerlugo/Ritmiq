-- Preserve the GTK contract while supplying ordering and playlist visibility
-- for the web and Electron clients. Files and download state stay on-device.
create function public.library_delta_web(p_since bigint default -1) returns jsonb
language sql stable security invoker set search_path='' as $$
with snapshot as materialized (select public.library_delta(p_since) as d)
select d || jsonb_build_object(
  'songs',coalesce((
    select jsonb_agg(s.item || jsonb_build_object('source',t.source,'created_at',t.created_at) order by s.n)
    from jsonb_array_elements(d->'songs') with ordinality as s(item,n)
    join public.tracks t on t.id=(s.item->>'id')::uuid and t.user_id=auth.uid()
  ),'[]'::jsonb),
  'lists',coalesce((
    select jsonb_agg(l.item || jsonb_build_object('created_at',p.created_at,'updated_at',p.updated_at,
      'is_offline',p.is_offline,'visibility',p.visibility,'source_playlist_id',p.source_playlist_id,
      'source_owner_id',p.source_owner_id) order by l.n)
    from jsonb_array_elements(d->'lists') with ordinality as l(item,n)
    join public.playlists p on p.id=(l.item->>'id')::uuid and p.user_id=auth.uid()
  ),'[]'::jsonb)
) from snapshot where d is not null and auth.uid() is not null
$$;
revoke all on function public.library_delta_web(bigint) from public,anon;
grant execute on function public.library_delta_web(bigint) to authenticated;
