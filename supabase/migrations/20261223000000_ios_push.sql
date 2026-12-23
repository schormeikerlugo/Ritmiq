-- APNs device tokens are opaque, variable-length bytes. Only the delivery
-- service may read them. A device can belong to just one account at a time.
create table public.ios_push_devices (
  installation uuid not null,
  environment text not null check (environment in ('development', 'production')),
  user_id uuid not null references auth.users(id) on delete cascade,
  token text not null check (token ~ '^([0-9a-f]{2}){16,255}$'),
  updated_at timestamptz not null default now(),
  primary key (installation, environment),
  unique (token, environment)
);
create index ios_push_owner on public.ios_push_devices(user_id);
alter table public.ios_push_devices enable row level security;
revoke all on public.ios_push_devices from public, anon, authenticated;
grant select, delete on public.ios_push_devices to service_role;

create function public.set_ios_push(p_installation uuid, p_environment text, p_token text)
returns void language plpgsql security definer set search_path = '' as $$
declare
  caller uuid := auth.uid();
begin
  if caller is null then
    raise exception 'Authentication required' using errcode = '42501';
  end if;
  if p_token is null then
    delete from public.ios_push_devices where installation = p_installation
      and environment = p_environment and user_id = caller;
    return;
  end if;
  delete from public.ios_push_devices where environment = p_environment
    and token = p_token and installation <> p_installation;
  insert into public.ios_push_devices (installation, environment, user_id, token)
    values (p_installation, p_environment, caller, p_token)
    on conflict (installation, environment) do update
      set token = excluded.token, updated_at = now()
      where ios_push_devices.user_id = caller;
  if not found then
    raise exception 'Installation unavailable' using errcode = '42501';
  end if;
end;
$$;
revoke all on function public.set_ios_push(uuid,text,text) from public, anon;
grant execute on function public.set_ios_push(uuid,text,text) to authenticated;
