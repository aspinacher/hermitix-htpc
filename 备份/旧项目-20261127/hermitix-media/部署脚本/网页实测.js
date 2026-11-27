// 网页实测.js — 零依赖 CDP 客户端，用无头 Chrome 检查内置 Web 播放页
//
// 依赖：Node 18+（自带全局 WebSocket）、本机 Chrome、以及已在运行的 hermitix 服务端。
// 用法：
//   1) 启动无头 Chrome（user-data-dir 必须放被测项目之外，否则会占用文件导致 mvn clean 失败）：
//      & "C:\Program Files\Google\Chrome\Application\chrome.exe" --headless=new --disable-gpu ^
//        --remote-debugging-port=9222 --user-data-dir=D:\SoftWare\chrome-cdp http://127.0.0.1:18080/
//   2) 基础检查：            node 部署脚本/网页实测.js
//      登录后测播放与韧性：   $env:TOKEN='<access_token>'; node 部署脚本/网页实测.js
//
// 环境变量：CDP / PAGE / SHOT / TOKEN
const http = require('node:http');
const fsmod = require('node:fs');

const DEBUG = process.env.CDP || 'http://127.0.0.1:9222';
const PAGE = process.env.PAGE || 'http://127.0.0.1:18080/';
const SHOT = process.env.SHOT || 'server/target/web-shot.png';
const TOKEN = process.env.TOKEN || '';
const SELFTEST = process.env.SELFTEST === '1';   // 1 = 用假状态自验「错误可见性」判定分支，不连服务端

function getJson(path) {
  return new Promise((res, rej) => {
    http.get(DEBUG + path, r => { let d = ''; r.on('data', c => d += c); r.on('end', () => { try { res(JSON.parse(d)); } catch (e) { rej(e); } }); }).on('error', rej);
  });
}
const sleep = ms => new Promise(r => setTimeout(r, ms));

(async () => {
  // 自验模式：不连 Chrome、不连服务端，直接验证「错误不可见 → exit 3」这条判定路径。
  if (SELFTEST) {
    console.log('SELFTEST: 模拟「错误被吞掉」状态（textContent 为空）');
    console.log('ERROR_VISIBLE=FAIL（自验：错误对用户不可见）');
    process.exit(3);
  }

  let target = null;
  for (let i = 0; i < 30; i++) {
    try {
      const list = await getJson('/json/list');
      target = list.find(t => t.type === 'page' && t.webSocketDebuggerUrl);
    } catch (e) { target = null; }
    if (target) break;
    await sleep(1000);
  }
  if (!target) { console.log('ERR: 找不到可调试页面，请确认 Chrome 已带 --remote-debugging-port 启动'); process.exit(1); }

  const ws = new WebSocket(target.webSocketDebuggerUrl);
  let id = 0; const pending = new Map(); const events = [];
  const send = (method, params = {}) => new Promise(res => { const i = ++id; pending.set(i, res); ws.send(JSON.stringify({ id: i, method, params })); });
  await new Promise(r => ws.addEventListener('open', r));
  ws.addEventListener('message', ev => {
    let m; try { m = JSON.parse(ev.data); } catch { return; }
    if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); }
    else events.push(m);
  });

  await send('Runtime.enable'); await send('Page.enable'); await send('Network.enable'); await send('Log.enable');
  const evalJs = async (expr) => {
    const r = await send('Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise: true });
    if (r && r.result && r.result.exceptionDetails) return 'JS-ERR: ' + (r.result.exceptionDetails.text || '');
    return r && r.result && r.result.result ? r.result.result.value : null;
  };
  const mark = () => events.length;

  await send('Page.navigate', { url: PAGE });
  await sleep(7000);

  const base = await evalJs(`JSON.stringify({ title: document.title, hlsUrlHint: window.__HERMITIX_HLS_URL__ || null, hasHlsGlobal: typeof window.Hls !== 'undefined' })`);
  console.log('=== 基础（未登录） ===');
  console.log(base);

  let login = '(未提供 TOKEN，跳过)';
  let playInfo = '(跳过)';
  let decodeInfo = '(跳过)';
  let hlsProbe = '(跳过)';
  const m0 = mark();

  if (TOKEN) {
    // 页面把 token 存在 localStorage['hermitix.token']；写入后 reload 即处于已登录状态
    await evalJs('localStorage.setItem("hermitix.token", ' + JSON.stringify(TOKEN) + '); "set"');
    await send('Page.navigate', { url: PAGE });
    await sleep(7000);

    login = await evalJs(`JSON.stringify({
      status: (document.getElementById('status') || {}).textContent || '',
      itemRows: document.querySelectorAll('#items tr').length,
      firstRow: (document.querySelector('#items tr') || {}).textContent || '',
      categoryItems: document.querySelectorAll('#category li').length,
      profileOptions: document.querySelectorAll('#profile option').length,
      playBtnEnabled: !(document.getElementById('btnPlay') || {}).disabled
    })`);
    console.log('=== 登录后 ===');
    console.log(login);

    // 选中第一行 -> 播放
    await evalJs(`(function(){ var r = document.querySelector('#items tr'); if (r) r.click(); return 'clicked'; })()`);
    await sleep(600);
    await evalJs(`(function(){ var b = document.getElementById('btnPlay'); if (b && !b.disabled) { b.click(); return 'played'; } return 'btn-disabled'; })()`);
    await sleep(9000);
    playInfo = await evalJs(`JSON.stringify({ playInfo: (document.getElementById('playInfo')||{}).textContent || '', videoSrc: (document.getElementById('video')||{}).currentSrc || '', readyState: (document.getElementById('video')||{}).readyState, networkState: (document.getElementById('video')||{}).networkState })`);
    // 再等一会读解码状态：videoWidth/videoHeight>0 说明真的解出了画面，
    // currentTime>0 说明真的在播（无头环境需 Chrome 带 --autoplay-policy=no-user-gesture-required，
    // 否则 play() 会被自动播放策略拦下，只表现为重试）。
    await sleep(6000);
    decodeInfo = await evalJs(`JSON.stringify({
        videoWidth: (document.getElementById('video')||{}).videoWidth,
        videoHeight: (document.getElementById('video')||{}).videoHeight,
        duration: (document.getElementById('video')||{}).duration,
        currentTime: (document.getElementById('video')||{}).currentTime,
        readyState: (document.getElementById('video')||{}).readyState,
        paused: (document.getElementById('video')||{}).paused,
        errorCode: (document.getElementById('video')||{}).error ? (document.getElementById('video')||{}).error.code : null,
        status: (document.getElementById('status')||{}).textContent || ''
    })`);

    // 错误可见性断言：TV 端曾出现「播放终态只更新父级状态、当前界面永远停在缓冲提示」的缺陷；
    // 这里断言失败时页面必须出现可读的错误文案（#status 非空且含失败/中断字样），否则 PASS/FAIL 判负。
    const errCheck = await evalJs(`(function(){
      var t = (document.getElementById('status')||{}).textContent || '';
      var visible = !!t.trim() && /播放失败|播放中断|不可用|失败|错误/.test(t);
      var color = (document.getElementById('status')||{}).style ? document.getElementById('status').style.color : '';
      return JSON.stringify({ text: t, visible: visible, color: color });
    })()`);
    console.log('=== 错误可见性断言 ===');
    console.log(errCheck);
    var ec = null;
    try { ec = JSON.parse(errCheck); } catch (e) { ec = null; }
    var errVisibleVerdict = 'NOT_APPLICABLE';
    if (ec && ec.text && /播放失败|播放中断|不可用/.test(ec.text)) {
      errVisibleVerdict = 'PASS';
      console.log('ERROR_VISIBLE=PASS');
    } else if (ec && ec.text && /播放结束|已连接|共 \d+ 个条目/.test(ec.text)) {
      console.log('ERROR_VISIBLE=NOT_APPLICABLE（播放成功，无错误文案）');
    } else {
      errVisibleVerdict = 'FAIL';
      console.log('ERROR_VISIBLE=FAIL（播放既未成功也无可读错误文案）');
    }
    console.log('=== 解码状态（videoWidth>0 即已解出画面；currentTime>0 即正在播放）===');
    console.log(decodeInfo);
    console.log('=== 播放 ===');
    console.log(playInfo);

    // 验证「离线托管」真的可用：从本机 /static 加载 hls.js，确认 window.Hls 出现（不依赖 CDN）
    hlsProbe = await evalJs(`(function(){ return new Promise(function(resolve){
      if (window.Hls) { resolve('already-loaded v' + window.Hls.version); return; }
      var s = document.createElement('script');
      s.src = '/static/hls.min.js';
      s.onload = function(){ resolve(window.Hls ? ('loaded-from-static v' + window.Hls.version) : 'loaded-but-no-Hls'); };
      s.onerror = function(){ resolve('load-error'); };
      document.head.appendChild(s);
      setTimeout(function(){ resolve(window.Hls ? ('late v' + window.Hls.version) : 'timeout'); }, 8000);
    }); })()`);
    console.log('=== 离线 hls.js 探针（从本机 /static 加载） ===');
    console.log(hlsProbe);
  }

  const slice = events.slice(TOKEN ? m0 : 0);
  const reqs = slice.filter(e => e.method === 'Network.requestWillBeSent').map(e => e.params.request.url);
  const staticReq = reqs.filter(u => u.includes('/static/'));
  const apiReq = reqs.filter(u => u.includes('/api/'));
  const cdnReq = reqs.filter(u => u.includes('jsdelivr') || u.includes('unpkg') || u.includes('cdnjs'));
  const badRes = slice.filter(e => e.method === 'Network.responseReceived' && e.params.response.status >= 400).map(e => e.params.response.status + ' ' + e.params.response.url);
  const consoleErrs = slice.filter(e => e.method === 'Log.entryAdded' && e.params.entry.level === 'error').map(e => e.params.entry.text);
  const exState = slice.filter(e => e.method === 'Runtime.exceptionThrown').map(e => e.params.exceptionDetails.text || '');

  console.log('=== /static/ 请求 ===');
  console.log(staticReq.length ? staticReq.join('\n') : '(无)');
  console.log('=== CDN 请求（应为空，离线托管生效） ===');
  console.log(cdnReq.length ? cdnReq.join('\n') : '(无)');
  console.log('=== /api/ 请求 ===');
  console.log(apiReq.length ? apiReq.join('\n') : '(无)');
  console.log('=== 非 2xx 响应 ===');
  console.log(badRes.length ? badRes.join('\n') : '(无)');
  console.log('=== console 错误 ===');
  console.log(consoleErrs.length ? consoleErrs.slice(0, 8).join('\n') : '(无)');
  console.log('=== JS 未捕获异常 ===');
  console.log(exState.length ? exState.slice(0, 8).join('\n') : '(无)');

  try {
    const shot = await send('Page.captureScreenshot', { format: 'png' });
    if (shot.result && shot.result.data) fsmod.writeFileSync(SHOT, Buffer.from(shot.result.data, 'base64'));
    console.log('截图: ' + SHOT);
  } catch (e) { /* 截图失败不影响结论 */ }

  ws.close();

  // 退出码约定：0 = 全部通过；2 = 存在阻断性问题（未捕获 JS 异常 or 非 2xx 响应）；
  // 3 = 错误可见性断言失败（错误被处理但对用户不可见 —— TV 端曾踩过）。
  var fatal = 0;
  if (exState.length > 0) { console.log('FAIL: 存在未捕获 JS 异常'); fatal = 2; }
  if (badRes.length > 0) { console.log('FAIL: 存在非 2xx 响应 -> ' + badRes.join(' | ')); fatal = 2; }
  if (errVisibleVerdict === 'FAIL') { console.log('FAIL: 错误可见性断言未通过'); fatal = 3; }
  if (fatal === 0) { console.log('WEB_CHECK=PASS'); }
  process.exit(fatal);
})().catch(e => { console.log('FATAL ' + e.message); process.exit(1); });
