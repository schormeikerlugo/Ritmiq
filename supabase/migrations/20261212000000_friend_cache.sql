-- Solo la lista del usuario autenticado, bajo las políticas de lectura existentes.
create function public.friend_changes(p_known jsonb default '{}'::jsonb)
returns jsonb language sql stable security invoker set search_path = ''
as $$
  with current_friends as (
    select f.friend_id as user_id, p.username, p.display_name, p.avatar_url,
           p.updated_at as version
    from public.mutual_friends f
    left join public.profiles p on p.user_id = f.friend_id
    where f.user_id = auth.uid()
  )
  select jsonb_build_object(
    'changed', coalesce((select jsonb_agg(to_jsonb(c) order by c.user_id)
      from current_friends c
      where c.version is null or (p_known -> c.user_id::text) is distinct from to_jsonb(c.version)), '[]'::jsonb),
    'removed', coalesce((select jsonb_agg(k) from jsonb_object_keys(p_known) as keys(k)
      where not exists (select 1 from current_friends c where c.user_id::text = k)), '[]'::jsonb)
  );
$$;
revoke execute on function public.friend_changes(jsonb) from public, anon;
grant execute on function public.friend_changes(jsonb) to authenticated;
alter publication supabase_realtime add table public.profiles;
