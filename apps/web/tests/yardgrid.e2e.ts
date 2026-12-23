import { test, expect } from '@playwright/test';

test.describe('YardGrid v2.0 Full-Stack Terminal E2E', () => {
  test('Journey 1: RBAC Viewer Read-Only Lock -> Switch to Yard Planner & Live SSE', async ({
    page,
  }) => {
    await page.goto('/');

    // 1. Login as Customs Viewer
    await page.getByTestId('demo-login-VIEWER').click();
    await expect(page.getByTestId('user-role-badge')).toHaveText('VIEWER');
    await expect(page.getByTestId('kpi-in-yard')).toContainText('28/208');

    // Verify Gate-In button is locked for VIEWER
    await expect(page.getByTestId('gate-in-btn')).toBeDisabled();

    // Switch to Housekeeping tab -> verify Execute button is locked for VIEWER
    await page.getByTestId('tab-housekeeping').click();
    await expect(page.getByTestId('execute-housekeeping-btn')).toBeDisabled();

    // 2. Switch Role to Yard Planner & verify LIVE SSE stream connects
    await page.getByTestId('sign-out-btn').click();
    await page.getByTestId('demo-login-YARD_PLANNER').click();
    await expect(page.getByTestId('user-role-badge')).toHaveText('YARD_PLANNER');
    await expect(page.getByTestId('sse-status')).toContainText('LIVE SSE');
  });

  test('Journey 2: Smart Gate-In -> Canvas Search -> Customs Hold Block/Release -> Atomic Buried Gate-Out', async ({
    page,
  }) => {
    await page.goto('/');
    await page.getByTestId('demo-login-YARD_PLANNER').click();
    await expect(page.getByTestId('kpi-in-yard')).toContainText('28/208');

    // 1. Recommend Slot + Smart Gate-In with canonical ISO 6346 CSQU3054383
    await page.getByTestId('gatein-container-no').fill('CSQU3054383');
    await page.getByTestId('recommend-slot-btn').click();
    await expect(page.getByTestId('notice-banner')).toContainText('Rust EDT Optimizer recommends');

    await page.getByTestId('gate-in-btn').click();
    await expect(page.getByTestId('notice-banner')).toContainText('Gated-in CSQU3054383');
    await expect(page.getByTestId('kpi-in-yard')).toContainText('29/208');

    // 2. Search for newly gated-in container & verify both search match pill and highlighted Bay Elevation slot appear
    await page.getByTestId('yard-search-input').fill('CSQU3054383');
    await expect(page.getByRole('button', { name: /CSQU3054383/ }).first()).toBeVisible();
    await expect(page.getByTestId('slot-CSQU3054383')).toBeVisible();
    await page.getByTestId('yard-search-input').fill('');

    // 3. Search for buried Tier-1 container MSKU907032 (Block A Bay 01 Row 1 Tier 1) and inspect it
    await page.getByTestId('yard-search-input').fill('MSKU907032');
    await page.getByRole('button', { name: /MSKU907032/ }).first().click();
    await expect(page.getByTestId('container-inspector')).toBeVisible();
    await expect(page.getByTestId('container-inspector')).toContainText('3 shifts');

    // 4. Place Customs Hold -> verify Gate-Out button becomes blocked
    await page.getByTestId('hold-reason-input').fill('E2E Customs Seal Check');
    await page.getByTestId('toggle-hold-btn').click();
    await expect(page.getByTestId('hold-blocked-banner')).toBeVisible();
    await expect(page.getByTestId('execute-gate-out-btn')).toBeDisabled();

    // 5. Release Customs Hold -> Execute Atomic 3-Shift Gate-Out & verify DEM/DET billing
    await page.getByTestId('toggle-hold-btn').click();
    await expect(page.getByTestId('hold-blocked-banner')).toBeHidden();
    await expect(page.getByTestId('execute-gate-out-btn')).toBeEnabled();

    await page.getByTestId('execute-gate-out-btn').click();
    await expect(page.getByTestId('notice-banner')).toContainText('Executed 3 crane rehandling shift(s)');
    await expect(page.getByTestId('kpi-in-yard')).toContainText('28/208');
    await expect(page.getByTestId('kpi-total-billed')).not.toHaveText('$0.00');
  });

  test('Journey 3: Reefer Excursion Alert -> Housekeeping Pre-Marshaling -> Audit Trail Verification', async ({
    page,
  }) => {
    await page.goto('/');
    await page.getByTestId('demo-login-YARD_PLANNER').click();
    await expect(page.getByTestId('kpi-in-yard')).toBeVisible();

    // 1. Log critical thermal excursion on Reefer Telemetry tab
    await page.getByTestId('tab-reefer').click();
    await page.getByTestId('reefer-temp-input').fill('-11.2');
    await page.getByTestId('submit-reefer-log-btn').click();
    await expect(page.getByTestId('notice-banner')).toContainText('CRITICAL');

    // 2. Switch to Housekeeping tab and execute overnight RTG pre-marshaling
    await page.getByTestId('tab-housekeeping').click();
    const initialInverted = Number(await page.getByTestId('hk-inverted-count').textContent());
    expect(initialInverted).toBeGreaterThan(0);

    await page.getByTestId('execute-housekeeping-btn').click();
    await expect(page.getByTestId('notice-banner')).toContainText('Pre-Marshaling complete');
    await expect(page.getByTestId('execute-housekeeping-btn')).toBeDisabled();

    // 3. Switch to History, Audit & CSV tab and verify Governance Audit Trail recorded all actions
    await page.getByTestId('tab-history').click();
    const auditText = await page.getByTestId('audit-log-list').textContent();
    expect(auditText).toContain('HOUSEKEEPING_EXECUTED');
    expect(auditText).toContain('REEFER_EXCURSION');
    expect(auditText).toContain('GATE_OUT');
    expect(auditText).toContain('CUSTOMS_HOLD_PLACED');
  });
});
