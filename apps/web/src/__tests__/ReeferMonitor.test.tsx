import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { describe, it, expect, vi } from 'vitest';
import { ReeferMonitor } from '../components/ReeferMonitor.js';
import type { ContainerRecord, ReeferReading } from '../api.js';

const REEFERS: ContainerRecord[] = [
  {
    id: 'rf-1',
    containerNo: 'MSCU5109242',
    shippingLine: 'MSC',
    sizeFt: 40,
    cargoType: 'REEFER',
    weightTons: 24.0,
    expectedPickupDays: 3,
    blockCode: 'B',
    bay: 1,
    rowNum: 1,
    tier: 2,
    status: 'IN_YARD',
    onHold: false,
    holdReason: null,
    reeferSetpointC: -18.0,
    lastTempC: -14.8,
    tempAlert: true,
    gateInAt: new Date().toISOString(),
    gateOutAt: null,
    totalBilledUsd: 0,
  },
];

const READINGS: ReeferReading[] = [
  {
    id: 'rd-1',
    containerId: 'rf-1',
    containerNo: 'MSCU5109242',
    tempC: -14.8,
    setpointC: -18.0,
    powerOk: true,
    isExcursion: true,
    severity: 'WARNING',
    recordedBy: 'crane@haiphong-icd.vn',
    recordedAt: new Date().toISOString(),
  },
];

describe('ReeferMonitor Component', () => {
  it('displays EXCURSION ALERT and submits telemetry for CRANE_OPERATOR', async () => {
    const onLog = vi.fn().mockResolvedValue(undefined);
    render(
      <ReeferMonitor
        reefers={REEFERS}
        readings={READINGS}
        role="CRANE_OPERATOR"
        busy={false}
        onLogReading={onLog}
      />,
    );

    expect(screen.getByText('EXCURSION ALERT')).toBeInTheDocument();
    fireEvent.change(screen.getByTestId('reefer-temp-input'), { target: { value: '-12.4' } });
    fireEvent.click(screen.getByTestId('submit-reefer-log-btn'));

    await waitFor(() => {
      expect(onLog).toHaveBeenCalledWith('rf-1', -12.4, true);
    });
  });

  it('disables telemetry submission for VIEWER role', () => {
    render(
      <ReeferMonitor
        reefers={REEFERS}
        readings={READINGS}
        role="VIEWER"
        busy={false}
        onLogReading={vi.fn()}
      />,
    );
    expect(screen.getByTestId('submit-reefer-log-btn')).toBeDisabled();
  });
});
