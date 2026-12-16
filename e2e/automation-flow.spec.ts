import { expect, test } from './fixtures/tauri'

/**
 * 自动化测试执行流程图与批量运行页面优化展示。
 */
test.describe('自动化测试流程图与批量运行体验', () => {
  test('自动化测试：执行流程页展示用例节点并支持点击编辑', async ({ app, page }) => {
    await app.goto('/automation')
    await page.locator('.suite-item', { hasText: '冒烟套件' }).click()

    await page.locator('.ant-tabs-tab', { hasText: '执行流程' }).click()
    const node = page.locator('.flow-case-node').first()
    await expect(node).toBeVisible()
    await expect(node).toContainText('获取用户列表')
    await expect(page.locator('.af-legend')).toBeVisible()

    await node.click()
    await expect(page.locator('.ant-drawer-title')).toContainText('编辑用例')
  })

  test('批量运行：展示失败即停配置与执行结果统计区', async ({ app, page }) => {
    await app.goto('/runner')
    await expect(page.getByText('遇到失败立即停止')).toBeVisible()
    await expect(page.getByText('通过率')).toBeVisible()
    await expect(page.getByText('还没有执行结果')).toBeVisible()
  })

  test('批量运行：执行后展示脚本日志，详情里可查看前后置脚本输出与断言', async ({ app, page }) => {
    await app.goto('/runner')
    await page.locator('.list-item', { hasText: '创建用户' }).click()
    await page.locator('.run-bar-actions').getByRole('button', { name: /开始执行/ }).click()

    await expect(page.locator('.result-card')).toContainText('脚本共输出')
    await expect(page.locator('.result-card .log-badge')).toContainText('3')
    await page.locator('.result-table').getByText('详情').click()

    const modal = page.locator('.ant-modal-content').filter({ hasText: '执行详情' })
    await expect(modal).toContainText('控制台输出')
    await expect(modal).toContainText('前置脚本：准备请求参数')
    await expect(modal).toContainText('后置脚本：检查响应')
    await expect(modal).toContainText('断言结果')
    await expect(modal).toContainText('状态码 200')
  })

  test('批量运行：前置脚本失败时保留脚本日志与错误原因', async ({ app, page }) => {
    await app.goto('/runner')
    await page.locator('.list-item', { hasText: '脚本异常示例' }).click()
    await page.locator('.run-bar-actions').getByRole('button', { name: /开始执行/ }).click()

    await expect(page.locator('.result-card .log-badge')).toContainText('1')
    await expect(page.locator('.result-table')).toContainText('前置脚本执行失败')
    await page.locator('.result-table').getByText('详情').click()

    const modal = page.locator('.ant-modal-content').filter({ hasText: '执行详情' })
    await expect(modal).toContainText('脚本执行出错')
    await expect(modal).toContainText('签名参数缺失')
    await expect(modal).toContainText('前置脚本开始')
  })

  test('请求调试：发送后自动切到脚本输出并展示前后置日志与断言', async ({ app, page }) => {
    await app.goto('/request/12?projectId=1')
    await page.locator('.send-btn').click()

    await expect(page.locator('.res-tabs .ant-tabs-tab-active')).toContainText('脚本输出')
    await expect(page.locator('.script-log-pill')).toContainText('日志 3')
    const panel = page.locator('.script-output')
    await expect(panel).toContainText('前置脚本：准备请求参数')
    await expect(panel).toContainText('后置脚本：检查响应')
    await expect(panel).toContainText('断言 2/2 通过')
  })

  test('请求调试：前置脚本报错导致请求未发出时，响应区也展示脚本日志与错误', async ({ app, page }) => {
    await app.goto('/request/13?projectId=1')
    await page.locator('.send-btn').click()

    await expect(page.locator('.res-standby.has-script-output')).toBeVisible()
    const panel = page.locator('.standby-script .script-output')
    await expect(panel).toContainText('脚本执行出错')
    await expect(panel).toContainText('签名参数缺失')
    await expect(panel).toContainText('前置脚本开始')
  })

  test('自动化测试：运行详情默认选中用例，并展示断言与脚本日志', async ({ app, page }) => {
    await app.goto('/automation')
    await page.locator('.suite-item', { hasText: '冒烟套件' }).click()
    await page.locator('.suite-actions').getByRole('button', { name: '运行' }).click()

    await expect(page.locator('.ant-drawer-title')).toContainText('运行 #900')
    const detail = page.locator('.case-detail-card')
    await expect(detail).toContainText('获取用户列表')
    await expect(detail).toContainText('状态码 200')
    await expect(detail.locator('.code-log').first()).toContainText('用户数量: 1')
  })
})
