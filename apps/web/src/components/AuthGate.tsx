import { useState } from 'react';
import { Box, Eye, Lock, ShieldCheck, Wrench } from 'lucide-react';
import { api, saveAuthSession, type UserProfile } from '../api.js';

interface Props {
  onAuthenticated: (token: string, user: UserProfile) => void;
}

const DEMO_ACCOUNTS = [
  {
    label: 'Yard Planner',
    role: 'YARD_PLANNER',
    email: 'planner@haiphong-icd.vn',
    password: 'Planner@2026',
    desc: 'Full TOS access · Customs Holds · Housekeeping · Audit Trail',
    icon: ShieldCheck,
    accent: 'border-emerald-500/40 bg-emerald-950/30 hover:border-emerald-400',
  },
  {
    label: 'Crane Operator',
    role: 'CRANE_OPERATOR',
    email: 'crane@haiphong-icd.vn',
    password: 'Crane@2026',
    desc: 'Gate-In · Manual RTG Relocate · Gate-Out · Reefer Telemetry',
    icon: Wrench,
    accent: 'border-sky-500/40 bg-sky-950/30 hover:border-sky-400',
  },
  {
    label: 'Customs Viewer',
    role: 'VIEWER',
    email: 'customs@haiphong-icd.vn',
    password: 'Viewer@2026',
    desc: 'Read-only 2D Map · Bay Elevation · DEM/DET Quotes · CSV Exports',
    icon: Eye,
    accent: 'border-amber-500/40 bg-amber-950/30 hover:border-amber-400',
  },
] as const;

export function AuthGate({ onAuthenticated }: Props) {
  const [email, setEmail] = useState('planner@haiphong-icd.vn');
  const [password, setPassword] = useState('Planner@2026');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const performLogin = async (targetEmail: string, targetPassword: string) => {
    setBusy(true);
    setError(null);
    try {
      const res = await api.login(targetEmail, targetPassword);
      saveAuthSession(res.token, res.user);
      onAuthenticated(res.token, res.user);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Authentication failed');
    } finally {
      setBusy(false);
    }
  };

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    void performLogin(email, password);
  };

  return (
    <div className="min-h-screen bg-[#060a12] text-slate-100 flex items-center justify-center p-6">
      <div className="w-full max-w-3xl rounded-2xl border border-slate-800 bg-slate-900/80 p-8 shadow-2xl space-y-6">
        <div className="flex items-center gap-3.5">
          <div className="flex h-11 w-11 items-center justify-center rounded-xl border border-amber-500/40 bg-amber-500/15 text-amber-400">
            <Box className="h-6 w-6" />
          </div>
          <div>
            <div className="flex items-center gap-2">
              <h1 className="text-xl font-bold tracking-tight text-white">YardGrid TOS v2.0</h1>
              <span className="rounded bg-slate-800 px-2 py-0.5 font-mono text-[10px] text-amber-300">
                Rust Axum · Postgres 16 · 2D Canvas
              </span>
            </div>
            <p className="text-xs text-slate-400 mt-0.5">
              Hai Phong ICD Container Yard Terminal Operating System — Select a Terminal Role to Sign In
            </p>
          </div>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
          {DEMO_ACCOUNTS.map((acc) => {
            const Icon = acc.icon;
            return (
              <button
                key={acc.role}
                type="button"
                disabled={busy}
                data-testid={`demo-login-${acc.role}`}
                onClick={() => void performLogin(acc.email, acc.password)}
                className={`rounded-xl border p-4 text-left transition-all disabled:opacity-50 ${acc.accent}`}
              >
                <div className="flex items-center justify-between">
                  <span className="text-sm font-bold text-white">{acc.label}</span>
                  <Icon className="h-4 w-4 text-slate-200" />
                </div>
                <div className="mt-1 font-mono text-[10px] text-slate-300">{acc.role}</div>
                <p className="mt-2 text-[11px] leading-relaxed text-slate-400">{acc.desc}</p>
              </button>
            );
          })}
        </div>

        <form onSubmit={handleSubmit} className="rounded-xl border border-slate-800 bg-slate-950/70 p-5 space-y-3">
          <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-slate-400">
            <Lock className="h-3.5 w-3.5 text-emerald-400" /> Terminal Operator Credentials
          </div>

          {error && (
            <div
              data-testid="auth-error"
              className="rounded-lg border border-rose-500/40 bg-rose-950/40 px-3 py-2 text-xs text-rose-200"
            >
              {error}
            </div>
          )}

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 text-xs">
            <div>
              <label htmlFor="login-email" className="block text-slate-400 mb-1">
                Operator Email
              </label>
              <input
                id="login-email"
                type="email"
                required
                value={email}
                onChange={(e) => setEmail(e.target.value)}
                className="w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-2 text-white"
              />
            </div>
            <div>
              <label htmlFor="login-password" className="block text-slate-400 mb-1">
                Password
              </label>
              <input
                id="login-password"
                type="password"
                required
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                className="w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-2 text-white"
              />
            </div>
          </div>

          <button
            type="submit"
            disabled={busy}
            className="w-full rounded-lg bg-emerald-500 py-2.5 text-xs font-bold text-slate-950 hover:bg-emerald-400 disabled:opacity-50"
          >
            {busy ? 'Authenticating...' : 'Sign In to Hai Phong ICD Terminal'}
          </button>
        </form>
      </div>
    </div>
  );
}
