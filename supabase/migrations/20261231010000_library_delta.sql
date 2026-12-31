-- One transactional counter per owner. The row lock serializes concurrent
-- writers; a sequence alone could skip an earlier uncommitted transaction.
create table public.library_clock (
  owner uuid primary key references auth.users(id) on delete cascade,
  rev bigint not null
);
create table public.library_dirty (
  owner uuid references public.library_clock(owner) on delete cascade,
  kind text not null, item uuid not null, rev bigint not null,
  primary key (owner,kind,item)
);
create index library_dirty_cursor on public.library_dirty(owner,rev);
alter table public.library_clock enable row level security;
alter table public.library_dirty enable row level security;
revoke all on public.library_clock,public.library_dirty from public,anon,authenticated;
grant select on public.library_clock,public.library_dirty to authenticated;
create policy own_clock on public.library_clock for select using (owner=auth.uid());
create policy own_dirty on public.library_dirty for select using (owner=auth.uid());

create function public.mark_library_dirty() returns trigger
language plpgsql security definer set search_path='' as $$
declare u uuid; k text; i uuid; r bigint; rowdata jsonb; previous_owner uuid; previous_id uuid;
begin
  for rowdata in select distinct x from unnest(array[
    case when tg_op <> 'INSERT' then to_jsonb(old) end,
    case when tg_op <> 'DELETE' then to_jsonb(new) end
  ]) x where x is not null loop
    if tg_table_name='playlist_tracks' then
      k:='playlists'; i:=(rowdata->>'playlist_id')::uuid;
      select user_id into u from public.playlists where id=i;
    else
      k:=tg_table_name; i:=(rowdata->>'id')::uuid; u:=(rowdata->>'user_id')::uuid;
    end if;
    if u is null or not exists(select 1 from auth.users where id=u) then continue; end if;
    -- A rename or reorder changes the payload but generally keeps the same key.
    if u=previous_owner and i=previous_id then continue; end if;
    previous_owner:=u; previous_id:=i;
    insert into public.library_clock as c values(u,1)
      on conflict(owner) do update set rev=c.rev+1 returning rev into r;
    insert into public.library_dirty values(u,k,i,r)
      on conflict(owner,kind,item) do update set rev=excluded.rev;
    if r%1024=0 then
      delete from public.library_dirty where owner=u and rev<=r-8192;
    end if;
  end loop;
  return null;
end $$;
revoke all on function public.mark_library_dirty() from public,anon,authenticated;
create trigger library_songs after insert or update or delete on public.tracks
  for each row execute function public.mark_library_dirty();
create trigger library_lists after insert or update or delete on public.playlists
  for each row execute function public.mark_library_dirty();
create trigger library_members after insert or update or delete on public.playlist_tracks
  for each row execute function public.mark_library_dirty();

create function public.library_delta(p_since bigint default -1) returns jsonb
language sql stable security invoker set search_path='' as $$
with clock as (
  select auth.uid() as uid, coalesce((select rev from public.library_clock where owner=auth.uid()),0) as rev
), state as (
  select *, (p_since is null or p_since<0 or p_since>rev or p_since<rev-8192) as reset from clock
), changes as materialized (
  select d.kind,d.item from public.library_dirty d,state s
  where d.owner=s.uid and not s.reset and d.rev>p_since
)
select jsonb_build_object('owner',s.uid,'rev',s.rev,'reset',s.reset,
  'replace',coalesce((select jsonb_agg(item) from changes where kind='tracks'),'[]'),
  'relists',coalesce((select jsonb_agg(item) from changes where kind='playlists'),'[]'),
  'songs',coalesce((select jsonb_agg(to_jsonb(t)-'created_at' order by t.created_at desc,t.id) from (
    select id,user_id,yt_id,title,artist,album,duration_seconds,cover_url,metadata_edited,created_at
    from public.tracks where user_id=s.uid and (s.reset or id in(select item from changes where kind='tracks'))
  ) t),'[]'),
  'lists',coalesce((select jsonb_agg(l) from (
    select id,user_id,name,sort_key,is_favorites,cover_url,
      coalesce((select jsonb_agg(track_id order by position,track_id) from public.playlist_tracks where playlist_id=p.id),'[]') as tracks
    from public.playlists p where user_id=s.uid and (s.reset or id in(select item from changes where kind='playlists'))
  ) l),'[]'),
  'ordering',case when s.reset or exists(select from changes where kind='playlists') then
    coalesce((select jsonb_agg(id order by is_favorites desc,sort_key desc,created_at,id)
      from public.playlists where user_id=s.uid),'[]') end
) from state s where s.uid is not null
$$;
revoke all on function public.library_delta(bigint) from public,anon;
grant execute on function public.library_delta(bigint) to authenticated;
