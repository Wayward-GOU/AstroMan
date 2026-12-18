import { expect, test } from './fixtures/tauri'

/**
 * 页面状态保留：离开再返回后，选中的工具 / 套件 / 未保存草稿仍然存在。
 * 依赖 App.vue 的路由级 keep-alive 与 usePageState 持久化。
 */
test.describe('页面状态保留', () => {
  test('工具箱：切换页面再回来仍停留在原工具', async ({ app, page }) => {
    await app.goto('/tools')

    await page.locator('.tools-nav-item', { hasText: '格式化转换' }).click()
    await page.locator('.tool-card').first().click()
    const title = page.locator('.tools-detail-title h2')
    await expect(title).toBeVisible()
    const before = (await title.innerText()).replace(/收藏|已收藏/g, '').trim()

    await page.locator('.nav-item', { hasText: '设置' }).click()
    await page.locator('.nav-item', { hasText: '工具箱' }).click()

    await expect(page.locator('.tools-detail-title h2')).toBeVisible()
    const after = (await page.locator('.tools-detail-title h2').innerText())
      .replace(/收藏|已收藏/g, '')
      .trim()
    expect(after).toBe(before)
  })

  test('工具箱：切换工具与切页返回后输入草稿仍在', async ({ app, page }) => {
    await app.goto('/tools')
    await page.locator('.tool-card', { hasText: 'JSON 格式化' }).click()
    const editor = page.locator('.cm-content').first()
    await editor.click()
    await page.keyboard.insertText('{"name":"astro"}')
    await expect(editor).toContainText('"astro"')
    await page.waitForTimeout(260)

    // 返回工具列表再进入同一工具，草稿从 sessionStorage 恢复
    await page.locator('.tools-back').click()
    await page.locator('.tool-card', { hasText: 'JSON 格式化' }).click()
    await expect(page.locator('.cm-content').first()).toContainText('"astro"')

    // 切到其他页面再回来，仍停留在该工具且内容还在
    await page.locator('.nav-item', { hasText: '设置' }).click()
    await page.locator('.nav-item', { hasText: '工具箱' }).click()
    await expect(page.locator('.cm-content').first()).toContainText('"astro"')
  })

  test('工具箱：数据工厂可用并按模板生成', async ({ app, page }) => {
    await app.goto('/tools?tool=data-factory')
    await expect(page.locator('.tools-detail-title h2')).toContainText('数据工厂')
    const editors = page.locator('.cm-content')
    await expect(editors).toHaveCount(2)
    await expect(editors.nth(1)).toContainText('"phone"')
    await page.getByRole('button', { name: /批量手机号/ }).click()
    await page.waitForTimeout(200)
    const output = (await editors.nth(1).innerText()).trim()
    expect(output).toMatch(/1[3-9]\d{9}/)
  })

  test('自动化测试：切页返回仍停留在原套件', async ({ app, page }) => {
    await app.goto('/automation')
    await page.locator('.suite-item', { hasText: '冒烟套件' }).click()
    await expect(page.locator('.suite-title h2')).toHaveText('冒烟套件')

    await page.locator('.nav-item', { hasText: '工作台' }).click()
    await page.locator('.nav-item', { hasText: '自动化测试' }).click()

    await expect(page.locator('.suite-title h2')).toHaveText('冒烟套件')
  })

  test('环境变量：切走再返回未保存草稿与提示仍在', async ({ app, page }) => {
    await app.goto('/environment/1')
    const valueInput = page.locator('.var-row .c-value input').first()
    await expect(valueInput).toHaveValue('https://api.example.com')

    await valueInput.fill('https://changed.example.com')
    await expect(page.getByText('有未保存修改')).toBeVisible()

    await page.locator('.nav-item', { hasText: '项目管理' }).click()
    await page.locator('.nav-back').click()

    await expect(page.locator('.var-row .c-value input').first()).toHaveValue(
      'https://changed.example.com',
    )
    await expect(page.getByText('有未保存修改')).toBeVisible()
  })
})
