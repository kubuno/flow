import { useQuery } from '@tanstack/react-query'
import { api } from '@kubuno/sdk'
import { FlaskConical } from 'lucide-react'

/**
 * Demo mode, as reported by the flow server (`GET /flow/settings`). The server
 * is the source of truth: the core hands it `KUBUNO_DEMO_MODE` when the whole
 * instance is a public demo. In the demo only internal nodes are available and
 * no credential for an external service can be stored.
 */
export function useFlowDemo(): boolean {
  const { data } = useQuery({
    queryKey: ['flow-module-info'],
    queryFn: () => api.get<{ demo?: boolean }>('/flow/settings').then(r => r.data),
    staleTime: Infinity,
  })
  return data?.demo === true
}

/** Short explanation shown where an external connection would normally be offered. */
export function DemoNotice({ children }: { children?: React.ReactNode }) {
  return (
    <div className="flex items-start gap-2 rounded-lg border border-[#e8824a]/30 bg-[#e8824a]/5 px-3 py-2 text-sm text-[#5f6368]">
      <FlaskConical size={16} className="mt-0.5 flex-shrink-0 text-[#e8824a]" />
      <p className="text-xs leading-relaxed">
        {children ?? 'Demo: external services (HTTP requests, AI, databases, e-mail and SaaS integrations) and their credentials are disabled. Only internal nodes are available.'}
      </p>
    </div>
  )
}
