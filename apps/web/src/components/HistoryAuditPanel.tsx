import { useState } from 'react';
import { Download, FileText, Lock, ShieldCheck } from 'lucide-react';
import type { AuditLogEntry, ContainerRecord, UserRole, YardMovement } from '../api.js';
import { roleAtLeast } from '../api.js';

interface Props {
  movements: YardMovement[];
  gatedOut: ContainerRecord[];
  auditLogs: AuditLogEntry[];
  role: UserRole;
  onDownloadManifest: () => void;
  onDownloadMovements: () => void;
}

export function HistoryAuditPanel({
  movements,
  gatedOut,
  auditLogs,
  role,
  onDownloadManifest,
  onDownloadMovements,
}: Props) {
  const [moveFilter, setMoveFilter] = useState<string>('ALL');
  const isPlanner = roleAtLeast(role, 'YARD_PLANNER');

  const filteredMoves =
    moveFilter === 'ALL' ? movements : movements.filter((m) => m.moveType === moveFilter);

  return (
    <div className="space-y-5">
      <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4 flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2 text-sm font-bold text-white">
          <FileText className="h-4 w-4 text-emerald-400" />
          Customs Manifest Exports, Crane Movements &amp; Governance Audit
        </div>
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            data-testid="download-manifest-csv-btn"
            onClick={onDownloadManifest}
            className="inline-flex items-center gap-1.5 rounded-lg border border-emerald-500/40 bg-emerald-500/15 px-3 py-1.5 text-xs font-semibold text-emerald-200 hover:bg-emerald-500/25"
          >
            <Download className="h-3.5 w-3.5" /> Manifest CSV
          </button>
          <button
            type="button"
            data-testid="download-movements-csv-btn"
            onClick={onDownloadMovements}
            className="inline-flex items-center gap-1.5 rounded-lg border border-sky-500/40 bg-sky-500/15 px-3 py-1.5 text-xs font-semibold text-sky-200 hover:bg-sky-500/25"
          >
            <Download className="h-3.5 w-3.5" /> Movements CSV
          </button>
        </div>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-2 gap-5">
        <div className="rounded-xl border border-slate-800 bg-slate-900/60 overflow-hidden">
          <div className="border-b border-slate-800 px-4 py-2.5 flex items-center justify-between gap-2">
            <span className="text-xs font-semibold uppercase tracking-wider text-slate-400">
              RTG Crane Movement Ledger
            </span>
            <div className="flex gap-1">
              {['ALL', 'GATE_IN', 'SHIFT', 'RELOCATE', 'GATE_OUT'].map((t) => (
                <button
                  key={t}
                  type="button"
                  onClick={() => setMoveFilter(t)}
                  className={`rounded px-2 py-0.5 font-mono text-[10px] ${
                    moveFilter === t
                      ? 'bg-emerald-500 text-slate-950 font-bold'
                      : 'bg-slate-800 text-slate-300 hover:bg-slate-700'
                  }`}
                >
                  {t}
                </button>
              ))}
            </div>
          </div>
          <div className="divide-y divide-slate-800/70 max-h-80 overflow-y-auto">
            {filteredMoves.map((mv) => (
              <div key={mv.id} className="px-4 py-2.5 text-xs space-y-1">
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-2">
                    <span className="rounded bg-slate-800 px-1.5 py-0.5 font-mono text-[10px] font-bold text-amber-300">
                      {mv.moveType}
                    </span>
                    <span className="font-mono font-bold text-white">{mv.containerNo}</span>
                  </div>
                  <span className="font-mono text-[10px] text-slate-400">
                    {mv.fromSlot ? `${mv.fromSlot} → ` : ''}
                    {mv.toSlot || 'OUT'}
                  </span>
                </div>
                <div className="flex items-center justify-between text-[11px] text-slate-400">
                  <span className="truncate">{mv.notes}</span>
                  <span className="font-mono text-[10px] text-slate-500 shrink-0 ml-2">
                    {mv.actorEmail || 'system'}
                  </span>
                </div>
              </div>
            ))}
          </div>
        </div>

        <div className="space-y-5">
          <div className="rounded-xl border border-slate-800 bg-slate-900/60 overflow-hidden">
            <div className="border-b border-slate-800 px-4 py-2.5 text-xs font-semibold uppercase tracking-wider text-slate-400">
              Gated-Out DEM/DET Billing Archive ({gatedOut.length})
            </div>
            <div className="divide-y divide-slate-800/70 max-h-40 overflow-y-auto">
              {gatedOut.length === 0 ? (
                <div className="px-4 py-3 text-xs text-slate-500">
                  No containers gated out yet in this session.
                </div>
              ) : (
                gatedOut.map((c) => (
                  <div key={c.id} className="flex items-center justify-between px-4 py-2 text-xs">
                    <div>
                      <span className="font-mono font-bold text-white">{c.containerNo}</span>
                      <span className="ml-2 text-slate-400">
                        {c.shippingLine} · {c.sizeFt}ft {c.cargoType}
                      </span>
                    </div>
                    <span className="font-mono font-bold text-emerald-400">
                      ${c.totalBilledUsd.toFixed(2)}
                    </span>
                  </div>
                ))
              )}
            </div>
          </div>

          <div className="rounded-xl border border-slate-800 bg-slate-900/60 overflow-hidden">
            <div className="border-b border-slate-800 px-4 py-2.5 flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-slate-400">
              <ShieldCheck className="h-3.5 w-3.5 text-emerald-400" />
              Planner Governance Audit Trail
            </div>
            {!isPlanner ? (
              <div className="p-4 flex items-center gap-2 text-xs text-amber-300">
                <Lock className="h-4 w-4" />
                Audit Trail restricted to YARD_PLANNER role.
              </div>
            ) : (
              <div
                data-testid="audit-log-list"
                className="divide-y divide-slate-800/70 max-h-52 overflow-y-auto"
              >
                {auditLogs.map((log) => (
                  <div key={log.id} className="px-4 py-2 text-xs space-y-0.5">
                    <div className="flex items-center justify-between font-mono text-[10px]">
                      <span className="font-bold text-emerald-300">{log.action}</span>
                      <span className="text-slate-500">
                        {log.actorEmail} ({log.actorRole})
                      </span>
                    </div>
                    <div className="text-slate-300">{log.summary}</div>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
