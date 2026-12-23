import { render, screen, fireEvent } from '@testing-library/react';
import { describe, it, expect, vi } from 'vitest';
import { BayElevationView } from '../components/BayElevationView.js';
import type { ContainerRecord, YardBlock } from '../api.js';

const BLOCK_B: YardBlock = {
  code: 'B',
  name: 'Block B · Reefer',
  bays: 4,
  rows: 4,
  maxTiers: 4,
  hasReeferPlugs: true,
  allowHazmat: false,
};

const CONTAINERS: ContainerRecord[] = [
  {
    id: 'c-1',
    containerNo: 'MNBU3091820',
    shippingLine: 'MAERSK',
    sizeFt: 40,
    cargoType: 'REEFER',
    weightTons: 26.0,
    expectedPickupDays: 1,
    blockCode: 'B',
    bay: 1,
    rowNum: 1,
    tier: 1,
    status: 'IN_YARD',
    onHold: true,
    holdReason: 'Customs Seal Check',
    reeferSetpointC: -18.0,
    lastTempC: -13.5,
    tempAlert: true,
    gateInAt: new Date(Date.now() - 8 * 86_400_000).toISOString(),
    gateOutAt: null,
    totalBilledUsd: 0,
  },
  {
    id: 'c-2',
    containerNo: 'MSCU5109242',
    shippingLine: 'MSC',
    sizeFt: 40,
    cargoType: 'REEFER',
    weightTons: 22.0,
    expectedPickupDays: 4,
    blockCode: 'B',
    bay: 1,
    rowNum: 1,
    tier: 2,
    status: 'IN_YARD',
    onHold: false,
    holdReason: null,
    reeferSetpointC: -18.0,
    lastTempC: -18.1,
    tempAlert: false,
    gateInAt: new Date().toISOString(),
    gateOutAt: null,
    totalBilledUsd: 0,
  },
];

describe('BayElevationView Component', () => {
  it('renders Customs Hold badge, Reefer excursion alert, TOP indicator, and invokes onSelectContainer', () => {
    const onSelect = vi.fn();
    render(
      <BayElevationView
        block={BLOCK_B}
        bay={1}
        containers={CONTAINERS}
        selectedContainerId={null}
        onSelectContainer={onSelect}
      />,
    );

    expect(screen.getByText('HOLD')).toBeInTheDocument();
    expect(screen.getByText(/-13\.5°C ALERT/)).toBeInTheDocument();
    expect(screen.getByText('TOP')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('slot-MNBU3091820'));
    expect(onSelect).toHaveBeenCalledWith(expect.objectContaining({ containerNo: 'MNBU3091820' }));
  });
});
