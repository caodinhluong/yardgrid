import { ArrowRight, CheckCircle2, Layers, Lock, Play, RefreshCw } from 'lucide-react';
import type { HousekeepingPlan, UserRole } from '../api.js';
import { roleAtLeast } from '../api.js';

interface Props {
  plan: HousekeepingPlan | null;
  role: UserRole;
  busy: boolean;
  onRefresh: () => void;
  onExecute: () => void;
}

export function HousekeepingPanel({ plan, role, busy, onRefresh, onExecute }: Props) {
  const canExecute = roleAtLeast(role, 'YARD_PLANNER');

  return (
    <div className="space-y-5">
      <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-5 flex flex-wrap items-center justify-between gap-4">
        <div>
          <div className="flex items-center gap-2">
            <Layers className="h-4 w-4 text-emerald-400" />
            <h2 className="text-base font-bold text-white">
              Overnight RTG Pre-Marshaling &amp; Yard Housekeeping Optimizer
            </h2>
          </div>
          <p className="text-xs text-slate-400 mt-1">
            Detects inverted EDT stacks (later-departing containers burying urgent pickups) and computes zero-inversion crane moves while preserving Customs Holds.
          </p>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            disabled={busy}
            onClick={onRefresh}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200 hover:bg-slate-800"
          >
            <RefreshCw className="h-3.5 w-3.5" /> Re-Scan Yard
          </button>
          <button
            type="button"
            data-testid="execute-housekeeping-btn"
            disabled={busy || !canExecute || !plan || plan.moves.length === 0}
            onClick={onExecute}
            className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-500 px-4 py-2 text-xs font-bold text-slate-950 hover:bg-emerald-400 disabled:opacity-40"
          >
            {canExecute ? <Play className="h-3.5 w-3.5" /> : <Lock className="h-3.5 w-3.5" />}
            {canExecute
              ? `Execute ${plan?.moves.length ?? 0} Pre-Marshaling Moves`
              : 'Planner Role Required'}
          </button>
        </div>
      </div>

      {plan && (
        <>
          <div className="grid grid-cols-2 lg:grid-cols-4 gap-4">
            <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
              <div className="text-xs text-slate-400">Inverted EDT Stacks</div>
              <div
                data-testid="hk-inverted-count"
                className="mt-1 font-mono text-2xl font-bold text-amber-400"
              >
                {plan.invertedStackCount}
              </div>
            </div>
            <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
              <div className="text-xs text-slate-400">Total Inversion Pairs</div>
              <div className="mt-1 font-mono text-2xl font-bold text-rose-400">
                {plan.totalInversionPairs}
              </div>
            </div>
            <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
              <div className="text-xs text-slate-400">Future Rehandles Prevented</div>
              <div className="mt-1 font-mono text-2xl font-bold text-emerald-400">
                {plan.rehandlesPrevented}
              </div>
            </div>
            <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
              <div className="text-xs text-slate-400">Planned Crane Moves</div>
              <div className="mt-1 font-mono text-2xl font-bold text-sky-400">
                {plan.moves.length}
              </div>
            </div>
          </div>

          <div className="grid grid-cols-1 lg:grid-cols-2 gap-5">
            <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-5 space-y-3">
              <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-400">
                Detected Inverted Stacks
              </h3>
              {plan.invertedStacks.length === 0 ? (
                <div className="flex items-center gap-2 rounded-lg border border-emerald-500/30 bg-emerald-950/20 p-4 text-xs text-emerald-300">
                  <CheckCircle2 className="h-4 w-4" />
                  All active stacks are EDT-optimal — zero future crane rehandles detected!
                </div>
              ) : (
                <div className="space-y-2">
                  {plan.invertedStacks.map((st) => (
                    <div
                      key={st.stackCode}
                      className="rounded-lg border border-amber-500/30 bg-amber-950/15 p-3 text-xs space-y-1"
                    >
                      <div className="flex items-center justify-between font-mono">
                        <span className="font-bold text-amber-300">Stack {st.stackCode}</span>
                        <span className="text-rose-300">{st.inversionPairs} inversion(s)</span>
                      </div>
                      <div className="text-slate-300">
                        Urgent buried <span className="font-mono font-semibold text-white">{st.earliestBuriedNo}</span> (EDT {st.earliestPickupDays}d) under{' '}
                        <span className="font-mono font-semibold text-white">{st.topContainerNo}</span> (EDT {st.topPickupDays}d)
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-5 space-y-3">
              <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-400">
                Recommended Pre-Marshaling Move Sequence
              </h3>
              {plan.moves.length === 0 ? (
                <p className="text-xs text-slate-400">No movable pre-marshaling crane shifts required.</p>
              ) : (
                <div className="space-y-2 max-h-80 overflow-y-auto">
                  {plan.moves.map((mv) => (
                    <div
                      key={mv.step}
                      className="flex items-center justify-between rounded-lg border border-slate-800 bg-slate-950 px-3 py-2 font-mono text-xs"
                    >
                      <span className="text-white">
                        #{mv.step} {mv.containerNo}
                      </span>
                      <span className="flex items-center gap-1.5 text-emerald-300">
                        {mv.fromCode} <ArrowRight className="h-3 w-3" /> {mv.toCode}
                      </span>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </div>
        </>
      )}
    </div>
  );
}
