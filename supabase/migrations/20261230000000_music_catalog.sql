-- Authenticated personal edits are separate from shared catalogue decisions.
-- No user identifiers in the public dictionary or in the client-facing views.
create schema if not exists music_private;
revoke all on schema music_private from public, anon, authenticated;

create table music_private.admins (
  account uuid primary key references auth.users on delete cascade
);
create table music_private.rights (
  yt_id text primary key,
  editor uuid references auth.users on delete set null,
  assigned timestamptz not null default now(),
  corrected_at timestamptz
);
-- An old library entry, play or pre-existing dictionary row is not evidence
-- of who first downloaded it. NULL reserves those entries for admin review.
insert into music_private.rights(yt_id)
select yt_id from (
  select yt_id from public.tracks union select yt_id from public.tracks_global
  union select yt_id from public.play_history
) old where yt_id ~ '^[A-Za-z0-9_-]{11}$';

create table music_private.receipts (
  token uuid primary key,
  track_id uuid not null references public.tracks on delete cascade,
  yt_id text not null,
  expires timestamptz not null default now() + interval '1 day'
);
create index on music_private.receipts(expires);
alter table public.tracks add column metadata_edited boolean not null default false;
create table music_private.edits (
  track_id uuid primary key references public.tracks on delete cascade,
  account uuid not null references auth.users on delete cascade,
  original_title text not null, original_artist text, original_album text,
  original_cover text, edited_at timestamptz not null default now()
);
create table music_private.suggestions (
  id uuid primary key default gen_random_uuid(),
  account uuid not null references auth.users on delete cascade,
  yt_id text not null, title text not null, artist text not null, album text,
  submitted timestamptz not null default now(), unique(account, yt_id)
);
create table music_private.jobs (
  yt_id text primary key, revision uuid not null default gen_random_uuid(),
  queued timestamptz not null default now()
);

-- The authenticated server reports a completed, full /download transfer.
-- The client separately confirms that the validated file was saved.
create function public.music_delivered(p_token uuid, p_track uuid, p_yt text)
returns void language plpgsql security definer set search_path = '' as $$
begin
  if not public.is_art_writer() then raise insufficient_privilege; end if;
  delete from music_private.receipts where expires < now();
  insert into music_private.receipts(token,track_id,yt_id)
    select p_token, t.id, t.yt_id from public.tracks t
    where t.id=p_track and t.yt_id=p_yt and t.source='youtube'
      and p_yt ~ '^[a-zA-Z0-9_-]{11}$'
      and not exists(select 1 from music_private.rights where yt_id=p_yt)
    on conflict do nothing;
end $$;

create function public.music_confirm(p_token uuid, p_track uuid)
returns boolean language plpgsql security definer set search_path = '' as $$
declare video text;
begin
  select yt_id into video from public.tracks where id=p_track and user_id=auth.uid();
  if video is null then return false; end if;
  if exists(select 1 from music_private.rights where yt_id=video) then return true; end if;
  delete from music_private.receipts
    where token=p_token and track_id=p_track and yt_id=video and expires>now();
  if not found then return false; end if;
  insert into music_private.rights(yt_id,editor) values(video,auth.uid())
    on conflict do nothing;
  return true;
end $$;

create function music_private.can_edit(video text)
returns boolean language sql stable security definer set search_path = '' as $$
  select exists(select 1 from music_private.admins where account=auth.uid())
      or exists(select 1 from music_private.rights where yt_id=video and editor=auth.uid());
$$;

-- Strip only explicit upload decorations. A title can itself contain a dash,
-- a language, a guest artist or an edition, so never split it speculatively.
create function music_private.clean(raw_title text, channel text)
returns table(title text,artist text) language plpgsql immutable set search_path = '' as $$
declare prefix text;
begin
  artist := nullif(btrim(regexp_replace(coalesce(channel,''), '([[:space:]]+-[[:space:]]*topic|vevo)[[:space:]]*$','','i')),'');
  title := btrim(regexp_replace(raw_title,'[[:space:]]+',' ','g'));
  title := btrim(regexp_replace(title,
    '([[:space:]]*[(\[][[:space:]]*(official( music)? (video|audio|lyric video)|video oficial|vídeo oficial|audio oficial|lyrics?|lyric video|letra|hd|hq|[48]k( upgrade)?|visuali[sz]er)[[:space:]]*[)\]])+$','','i'));
  prefix := substring(title from '^(.+?) [–—-] ');
  if length(prefix)>1 and lower(btrim(prefix))=lower(artist) then
    title := btrim(substr(title,length(prefix)+4));
  end if;
  if coalesce(title,'')='' then title:=raw_title; end if;
  artist := coalesce(artist,channel);
  return next;
end $$;

create function music_private.on_track() returns trigger
language plpgsql security definer set search_path = '' as $$
declare changes record;
begin
  if tg_op='UPDATE' then
    if (new.title,new.artist,new.album,new.cover_url) is distinct from
       (old.title,old.artist,old.album,old.cover_url) then
      insert into music_private.edits(track_id,account,original_title,original_artist,original_album,original_cover)
        values(old.id,old.user_id,old.title,old.artist,old.album,old.cover_url)
        on conflict(track_id) do update set edited_at=now();
    end if;
    return new;
  end if;
  if new.source<>'youtube' or new.yt_id is null or exists(
    select 1 from public.tracks t where t.user_id=new.user_id and t.yt_id=new.yt_id
  ) then return new; end if;
  select g.title,g.artist,g.album into changes from public.tracks_global g
    join music_private.rights r using(yt_id) where g.yt_id=new.yt_id and r.corrected_at is not null;
  if found then
    new.title:=changes.title; new.artist:=changes.artist; new.album:=coalesce(changes.album,new.album);
  else
    select * into changes from music_private.clean(new.title,new.artist);
    new.title:=changes.title; new.artist:=changes.artist;
  end if;
  return new;
end $$;
create function music_private.mark_edit() returns trigger
language plpgsql set search_path = '' as $$
begin
  if (new.title,new.artist,new.album,new.cover_url) is distinct from
     (old.title,old.artist,old.album,old.cover_url) then new.metadata_edited:=true; end if;
  return new;
end $$;
create trigger music_new before insert on public.tracks for each row execute function music_private.on_track();
create trigger music_mark before update on public.tracks for each row execute function music_private.mark_edit();
create trigger music_history after update on public.tracks for each row execute function music_private.on_track();

create function public.music_access(p_track uuid) returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object('can_edit',music_private.can_edit(t.yt_id),
    'can_restore',e.track_id is not null,'version',t.updated_at,
    'title',t.title,'artist',t.artist,'album',t.album,'cover_url',t.cover_url)
  from public.tracks t left join music_private.edits e on e.track_id=t.id and e.account=auth.uid()
  where t.user_id=auth.uid() and t.id=p_track;
$$;

create function public.music_art() returns jsonb
language sql stable security definer set search_path = '' as $$
  select coalesce(jsonb_object_agg(t.yt_id,jsonb_build_object('cover',a.cover_url,
    'artist',a.matched_artist,'portrait',a.artist_image_url,'title',a.matched_title)), '{}'::jsonb)
  from public.tracks t join public.track_art a on a.yt_id=t.yt_id
  where t.user_id=auth.uid() and a.status='found' and a.score>=0.62;
$$;

create function music_private.publish(video text, name text, performer text, record_name text)
returns void language plpgsql security definer set search_path = '' as $$
begin
  if not music_private.can_edit(video) or video is null or video !~ '^[a-zA-Z0-9_-]{11}$'
    then raise insufficient_privilege; end if;
  if nullif(btrim(performer),'') is null then raise exception 'artist required'; end if;
  insert into music_private.rights(yt_id,corrected_at) values(video,now())
    on conflict(yt_id) do update set corrected_at=now();
  insert into public.tracks_global(yt_id,title,artist,album,duration_seconds)
    values(video,name,performer,record_name,(select duration_seconds from public.tracks
      where yt_id=video and user_id=auth.uid() limit 1))
    on conflict(yt_id) do update set title=excluded.title,artist=excluded.artist,album=excluded.album,last_seen_at=now();
  insert into music_private.jobs(yt_id) values(video)
    on conflict(yt_id) do update set revision=gen_random_uuid(),queued=now();
end $$;

create function public.music_edit(p_track uuid,p_version timestamptz,p_title text,p_artist text,
  p_album text,p_cover text,p_action text default 'personal')
returns jsonb language plpgsql security definer set search_path = '' as $$
declare t public.tracks; e music_private.edits;
begin
  select * into t from public.tracks where id=p_track and user_id=auth.uid() for update;
  if not found then raise insufficient_privilege; end if;
  if t.updated_at is distinct from p_version then raise exception 'stale edit' using errcode='40001'; end if;
  if p_action='restore' then
    select * into strict e from music_private.edits where track_id=t.id and account=auth.uid();
    update public.tracks set title=e.original_title,artist=e.original_artist,album=e.original_album,
      cover_url=e.original_cover where id=t.id returning * into t;
    delete from music_private.edits where track_id=t.id;
    update public.tracks set metadata_edited=false where id=t.id returning * into t;
  else
    p_title:=nullif(btrim(p_title),''); p_artist:=nullif(btrim(p_artist),'');
    p_album:=nullif(btrim(p_album),''); p_cover:=nullif(btrim(p_cover),'');
    if p_title is null or greatest(length(p_title),length(p_artist),length(p_album))>500
      or (p_cover is distinct from t.cover_url and p_cover is not null
          and (length(p_cover)>2048 or p_cover !~ '^https://([a-z0-9-]+\.)*(mzstatic\.com|dzcdn\.net|ytimg\.com|deezer\.com)/'))
      then raise exception 'invalid metadata'; end if;
    if p_action='catalog' then
      perform music_private.publish(t.yt_id,p_title,p_artist,p_album);
    elsif p_action='suggest' then
      if p_artist is null or t.yt_id is null then raise exception 'artist and video required'; end if;
      insert into music_private.suggestions(account,yt_id,title,artist,album)
        values(auth.uid(),t.yt_id,p_title,p_artist,p_album)
        on conflict(account,yt_id) do update set id=gen_random_uuid(),title=excluded.title,
          artist=excluded.artist,album=excluded.album,submitted=now();
    elsif p_action is distinct from 'personal' then raise exception 'invalid action'; end if;
    update public.tracks set title=p_title,artist=p_artist,album=p_album,cover_url=p_cover
      where id=t.id returning * into t;
  end if;
  return to_jsonb(t)-'file_path'-'user_id';
end $$;

create function public.music_review() returns jsonb
language sql stable security definer set search_path = '' as $$
  with items as (
    select t.id,t.title,t.artist,t.album,t.updated_at,t.created_at,e.track_id as edited,
      c.title as clean_title,c.artist as clean_artist,g.title as shared_title,g.artist as shared_artist,
      a.matched_title,a.matched_artist,a.score,a.status
    from public.tracks t
    cross join lateral music_private.clean(t.title,t.artist) c
    left join music_private.edits e on e.track_id=t.id
    left join music_private.rights r on r.yt_id=t.yt_id
    left join public.tracks_global g on g.yt_id=r.yt_id and r.corrected_at is not null
    left join public.track_art a on a.yt_id=t.yt_id
    where t.user_id=auth.uid() and t.source='youtube' and t.yt_id is not null
  ), proposals as (
    select *,coalesce(shared_title,case when score>=0.88 and status='found' and
      lower(matched_artist)=lower(clean_artist) and
      clean_title !~* '\m(feat|ft|remix|mix|live|directo|en vivo|acoustic|acústico|cover|karaoke|instrumental|slowed|remaster(ed)?|edit|version|versión|sped up)\M'
      and matched_title !~* '\m(remix|mix|live|directo|en vivo|acoustic|acústico|cover|karaoke|instrumental|slowed|remaster(ed)?|edit|version|versión|sped up)\M'
      then matched_title end,clean_title) as proposed,
      coalesce(shared_artist,clean_artist) as performer
    from items
  ), summary as (
    select id,title,artist,album,updated_at,proposed,performer,
      case when edited is not null then 'protected'
       when (title,artist) is not distinct from (proposed,performer)
        then case when status='found' or shared_title is not null then 'matched' else 'unknown' end
       when updated_at<=created_at+interval '1 second'
         and (proposed,performer) is not distinct from (clean_title,clean_artist)
         and clean_artist is not null then 'safe'
       else 'review' end as kind
    from proposals
  )
  select jsonb_build_object('total',count(*),'matched',count(*) filter(where kind='matched'),
    'protected',count(*) filter(where kind='protected'),'unknown',count(*) filter(where kind='unknown'),
    'changes',coalesce(jsonb_agg(to_jsonb(summary) order by title,id) filter(where kind in ('safe','review')),'[]'::jsonb),
    'inbox',case when exists(select 1 from music_private.admins where account=auth.uid())
      then coalesce((select jsonb_agg(jsonb_build_object('id',s.id,'title',s.title,'artist',s.artist,
          'album',s.album,'yt_id',s.yt_id,'previous',g.title,'previous_artist',g.artist) order by s.submitted)
        from music_private.suggestions s left join public.tracks_global g using(yt_id)),'[]'::jsonb)
      else '[]'::jsonb end) from summary;
$$;

create function public.music_apply(p_items jsonb) returns integer
language plpgsql security definer set search_path = '' as $$
declare n integer;
begin
  if jsonb_typeof(p_items)<>'array' or jsonb_array_length(p_items) not between 1 and 2000
    then raise exception 'invalid selection'; end if;
  with proposed as (
    select * from jsonb_to_recordset(public.music_review()->'changes')
      as x(id uuid,updated_at timestamptz,proposed text,performer text,kind text)
  ), checked as (
    select a.* from proposed a join jsonb_to_recordset(p_items)
      as b(id uuid,updated_at timestamptz,proposed text,performer text)
      on a.id=b.id and a.updated_at=b.updated_at and a.proposed=b.proposed
      and a.performer is not distinct from b.performer
      where a.kind='safe' or jsonb_array_length(p_items)=1
  )
  update public.tracks t set title=c.proposed,artist=c.performer from checked c
    where t.id=c.id and t.updated_at=c.updated_at and t.user_id=auth.uid();
  get diagnostics n = row_count;
  if n<>jsonb_array_length(p_items) then raise exception 'stale selection' using errcode='40001'; end if;
  return n;
end $$;

create function public.music_decide(p_id uuid,p_approve boolean) returns void
language plpgsql security definer set search_path = '' as $$
declare s music_private.suggestions;
begin
  if not exists(select 1 from music_private.admins where account=auth.uid()) then raise insufficient_privilege; end if;
  delete from music_private.suggestions where id=p_id returning * into strict s;
  if p_approve then perform music_private.publish(s.yt_id,s.title,s.artist,s.album); end if;
end $$;

create function public.music_jobs(p_done uuid default null) returns jsonb
language plpgsql security definer set search_path = '' as $$
begin
  if not public.is_art_writer() then raise insufficient_privilege; end if;
  if p_done is not null then delete from music_private.jobs where revision=p_done; return '[]'::jsonb; end if;
  return coalesce((select jsonb_agg(to_jsonb(q)) from (
    select j.revision,g.yt_id,g.title,g.artist,g.duration_seconds
    from music_private.jobs j join public.tracks_global g using (yt_id) order by j.queued limit 10
  ) q),'[]'::jsonb);
end $$;

revoke all on all functions in schema music_private from public,anon,authenticated;
revoke all on function public.music_art(), public.music_delivered(uuid,uuid,text), public.music_confirm(uuid,uuid),
  public.music_access(uuid), public.music_review(), public.music_edit(uuid,timestamptz,text,text,text,text,text),
  public.music_apply(jsonb),public.music_decide(uuid,boolean), public.music_jobs(uuid) from public,anon;
grant execute on function public.music_art(), public.music_delivered(uuid,uuid,text), public.music_confirm(uuid,uuid),
  public.music_access(uuid), public.music_review(), public.music_edit(uuid,timestamptz,text,text,text,text,text),
  public.music_apply(jsonb),public.music_decide(uuid,boolean), public.music_jobs(uuid) to authenticated;
