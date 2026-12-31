-- Run against an isolated, migrated database with psql -v ON_ERROR_STOP=1.
begin;
insert into auth.users(id) select ('00000000-0000-4000-8000-00000000000'||i)::uuid from generate_series(1,4) i;
insert into public.prefetch_principals(user_id) values('00000000-0000-4000-8000-000000000003');
insert into music_private.admins values('00000000-0000-4000-8000-000000000004');
insert into public.tracks(id,user_id,source,yt_id,title,artist)
select ('10000000-0000-4000-8000-00000000000'||i)::uuid,
       ('00000000-0000-4000-8000-00000000000'||i)::uuid,
       'youtube','Example1234','Belanova - Me Pregunto (Official Video) [HD]','BelanovaVEVO'
from generate_series(1,2) i;
insert into public.tracks(id,user_id,source,yt_id,title,artist) values
 ('10000000-0000-4000-8000-000000000003','00000000-0000-4000-8000-000000000001',
  'youtube','Example1235','Me Pregunto (En vivo)','Belanova - Topic');
insert into music_private.rights(yt_id) values('Example1235');
set local role authenticated;
do $$
declare a uuid:='10000000-0000-4000-8000-000000000001'; b uuid:='10000000-0000-4000-8000-000000000002';
  c uuid:='10000000-0000-4000-8000-000000000003'; ticket uuid:=gen_random_uuid();
  first_user text:='00000000-0000-4000-8000-000000000001'; second_user text:='00000000-0000-4000-8000-000000000002';
  writer text:='00000000-0000-4000-8000-000000000003'; admin_id text:='00000000-0000-4000-8000-000000000004';
  version timestamptz; proposal uuid;
begin
  perform set_config('request.jwt.claim.sub',first_user,true);
  assert public.music_access(a)->>'title'='Me Pregunto';
  assert public.music_access(a)->>'artist'='Belanova';
  assert public.music_art()='{}'::jsonb;
  assert public.music_access(c)->>'title'='Me Pregunto (En vivo)';
  assert public.music_access(b) is null;
  assert not public.music_confirm(ticket,a);
  begin
    perform public.music_delivered(ticket,a,'Example1234');
    raise exception 'untrusted server accepted';
  exception when insufficient_privilege then null; end;
  perform set_config('request.jwt.claim.sub',writer,true);
  perform public.music_delivered(ticket,a,'Example1234');
  perform public.music_delivered(gen_random_uuid(),c,'Example1235');
  perform set_config('request.jwt.claim.sub',second_user,true);
  assert not public.music_confirm(ticket,b);
  assert not public.music_confirm(ticket,a);
  perform set_config('request.jwt.claim.sub',first_user,true);
  assert public.music_confirm(ticket,a);
  assert public.music_access(a)->>'can_edit'='true';
  assert public.music_access(c)->>'can_edit'='false';
  version:=(public.music_access(a)->>'version')::timestamptz;
  perform public.music_edit(a,version,'Título compartido','Belanova',null,null,'catalog');
  assert public.music_review()->>'protected'='1';
  perform set_config('request.jwt.claim.sub',second_user,true);
  assert public.music_access(b)->>'title'='Me Pregunto';
  assert public.music_access(b)->>'can_edit'='false';
  version:=(public.music_access(b)->>'version')::timestamptz;
  begin
    perform public.music_edit(b,version,'Ataque','Otro',null,null,'catalog');
    raise exception 'forbidden update accepted';
  exception when insufficient_privilege then null; end;
  begin
    perform public.music_apply(jsonb_set(public.music_review()->'changes','{0,proposed}','"Otro"'));
    raise exception 'stale preview accepted';
  exception when serialization_failure then null; end;
  assert public.music_apply(public.music_review()->'changes')=1;
  assert public.music_access(b)->>'title'='Título compartido';
  perform public.music_edit(b,version,null,null,null,null,'restore');
  assert public.music_access(b)->>'title'='Me Pregunto';
  perform public.music_edit(b,version,'Propuesta','Belanova',null,null,'suggest');
  assert public.music_review()->'inbox'='[]'::jsonb;
  begin
    perform public.music_decide(gen_random_uuid(),true);
    raise exception 'non-admin handled a suggestion';
  exception when insufficient_privilege then null; end;
  perform set_config('request.jwt.claim.sub',admin_id,true);
  proposal:=(public.music_review()->'inbox'->0->>'id')::uuid;
  perform public.music_decide(proposal,true);
  perform set_config('request.jwt.claim.sub',writer,true);
  assert public.music_jobs()->0->>'title'='Propuesta';
  perform public.music_jobs((public.music_jobs()->0->>'revision')::uuid);
  assert public.music_jobs()='[]'::jsonb;
end $$;
rollback;
