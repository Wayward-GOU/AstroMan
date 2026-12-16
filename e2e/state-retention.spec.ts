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
