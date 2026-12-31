-- Version feedback is separate from edit rights and from private play history.
create table music_private.audio_reports (
  id uuid primary key default gen_random_uuid(),
  account uuid not null references auth.users on delete cascade,
  video text not null check (video ~ '^[A-Za-z0-9_-]{11}$'),
  reason text not null check (reason in ('preferred','intro','outro','different','cover','incomplete','poor','artist')),
  metadata jsonb not null,
  submitted timestamptz not null default now(),
  unique (account,video)
);
create table music_private.audio_versions (
  video text primary key,
  reason text not null,
  metadata jsonb not null,
  reviewed timestamptz not null default now()
);
revoke all on music_private.audio_reports,music_private.audio_versions from public,anon,authenticated;
alter table music_private.audio_reports enable row level security;
alter table music_private.audio_versions enable row level security;

create function public.audio_report(p_video text,p_reason text,p_metadata jsonb)
returns void language plpgsql security definer set search_path='' as $$
declare u uuid:=auth.uid(); clean jsonb;
begin
  if u is null then raise insufficient_privilege; end if;
  if nullif(btrim(p_metadata->>'title'),'') is null or octet_length(p_metadata::text)>8192
    then raise exception 'invalid metadata'; end if;
  clean:=jsonb_build_object('title',left(p_metadata->>'title',500),
    'artist',left(p_metadata->>'artist',500),'album',left(p_metadata->>'album',500),
    'duration',case when p_metadata->>'duration' ~ '^[0-9]{1,5}$' then (p_metadata->>'duration')::int end,
    'reference',case when p_metadata->>'reference' ~ '^[0-9]{1,5}$' then (p_metadata->>'reference')::int end,
    'source',left(p_metadata->>'source',32),'isrc',left(p_metadata->>'isrc',16));
  if (select count(*) from music_private.audio_reports where account=u and submitted>now()-interval '1 hour')>=40
    then raise exception 'too many reports'; end if;
  insert into music_private.audio_reports(account,video,reason,metadata)
    values(u,p_video,p_reason,clean)
    on conflict(account,video) do update set id=gen_random_uuid(),reason=excluded.reason,
      metadata=excluded.metadata,submitted=now();
end $$;

create function public.audio_versions(p_videos text[])
returns jsonb language sql stable security definer set search_path='' as $$
  select coalesce(jsonb_object_agg(video,metadata || jsonb_build_object(
    'approved',reason='preferred','warning',reason<>'preferred','reason',reason,'reviewed',reviewed)), '{}'::jsonb)
  from music_private.audio_versions where video=any(p_videos) and cardinality(p_videos)<=200 and auth.uid() is not null;
$$;

create function public.audio_inbox()
returns jsonb language sql stable security definer set search_path='' as $$
  select case when exists(select 1 from music_private.admins where account=auth.uid()) then
    coalesce((select jsonb_agg(to_jsonb(r)) from (select id,video,reason,metadata,submitted
      from music_private.audio_reports order by submitted limit 100) r),'[]'::jsonb)
    else '[]'::jsonb end;
$$;

create function public.audio_decide(p_id uuid,p_approve boolean)
returns void language plpgsql security definer set search_path='' as $$
declare r music_private.audio_reports;
begin
  if not exists(select 1 from music_private.admins where account=auth.uid()) then raise insufficient_privilege; end if;
  delete from music_private.audio_reports where id=p_id returning * into strict r;
  if p_approve then
    insert into music_private.audio_versions(video,reason,metadata) values(r.video,r.reason,r.metadata)
      on conflict(video) do update set reason=excluded.reason,metadata=excluded.metadata,reviewed=now();
  end if;
end $$;

revoke all on function public.audio_report(text,text,jsonb), public.audio_versions(text[]),
  public.audio_inbox(),public.audio_decide(uuid,boolean) from public,anon;
grant execute on function public.audio_report(text,text,jsonb), public.audio_versions(text[]),
  public.audio_inbox(),public.audio_decide(uuid,boolean) to authenticated;
