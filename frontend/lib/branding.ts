import { useQuery } from '@tanstack/react-query';
import { AXIOS_INSTANCE } from '@/lib/rust_api/custom-axios';

export interface Branding {
  title: string;
  subtitle: string;
  logo_url?: string;
}

export const DEFAULT_BRANDING: Branding = {
  title: 'ANPR Dashboard',
  subtitle: 'Live Traffic & Access Control',
};

export const brandingKeys = { current: ['branding'] as const };

export function useBranding() {
  const query = useQuery({
    queryKey: brandingKeys.current,
    queryFn: () => AXIOS_INSTANCE.get<Branding>('/api/branding').then((r) => r.data),
    staleTime: 60_000,
  });

  return {
    ...query,
    branding: query.data ?? DEFAULT_BRANDING,
  };
}
