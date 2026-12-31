-- Isolated database only. Use psql -v ON_ERROR_STOP=1 after the migration.
begin;
insert into auth.users(id) values ('00000000-0000-4000-8000-000000000001'),
  ('00000000-0000-4000-8000-000000000002');
insert into music_private.admins(account) values ('00000000-0000-4000-8000-000000000002');
set local role authenticated;
do $$
declare
  member text:='00000000-0000-4000-8000-000000000001';
  admin_id text:='00000000-0000-4000-8000-000000000002';
  report_id uuid;
  versions jsonb;
begin
  perform set_config('request.jwt.claim.sub',member,true);
  perform public.audio_report('demo0000000','intro','{"title":"Test","artist":"Atlas","reference":180,"duration":212,"file_path":"private"}');
  assert public.audio_inbox()='[]'::jsonb;
  assert public.audio_versions(array['demo0000000'])='{}'::jsonb;
  begin
    perform public.audio_decide(gen_random_uuid(),true);
    raise exception 'Unexpected moderation privilege';
  exception when insufficient_privilege then null;
  end;
  perform set_config('request.jwt.claim.sub',admin_id,true);
  report_id:=(public.audio_inbox()->0->>'id')::uuid;
  perform set_config('request.jwt.claim.sub',member,true);
  perform public.audio_report('demo0000000','outro','{"title":"Test","artist":"Atlas","file_path":"private"}');
  perform set_config('request.jwt.claim.sub',admin_id,true);
  begin
    perform public.audio_decide(report_id,true);
    raise exception 'Accepted a superseded report';
  exception when no_data_found then null;
  end;
  perform public.audio_decide((public.audio_inbox()->0->>'id')::uuid,true);
  perform set_config('request.jwt.claim.sub',member,true);
  versions:=public.audio_versions(array['demo0000000']);
  assert versions->'demo0000000'->>'warning'='true';
  assert versions->'demo0000000'->>'reason'='outro';
  assert not (versions->'demo0000000' ?| array['file_path','account']);
  assert public.audio_versions(array['demo0000001'])='{}'::jsonb;
end $$;
rollback;
