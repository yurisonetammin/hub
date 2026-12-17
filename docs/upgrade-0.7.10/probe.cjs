// Run with Node + Playwright against the existing production dist. No Tauri process or external service.
const { chromium } = require("playwright");
const fs = require("node:fs");
const path = require("node:path");
const { createHash } = require("node:crypto");
const dist = path.resolve(__dirname, "../../apps/desktop/dist");

function installFixture() {
  const c = (id, name, status) => ({
    id, room:"r1", cwd:"E:/demo/storefront", engine:"codex", name, status, pending:status==="approval"
  });
  const chats = [c("pay", "结账重试与幂等保护", "approval"), c("a", "草稿 A", "idle"), c("b", "草稿 B", "idle")];
  const projects = [{id:"p1",name:"storefront",root:chats[0].cwd,rooms:[{id:"r1",name:"项目群"}],chats,pendingCount:1}];
  const items = Array.from({length:60},(_,i)=>({
    id:"t"+i,kind:i===2?"task":"message",text:"检查项目中的第 "+i+" 项变更",at:1800000000000+i*1000
  }));
  const messages = Array.from({length:12},(_,i)=>({
    id:i,role:i%2?"assistant":"user",text:i%2?"已检查写入路径，等待执行沙箱内的回归测试。":"请检查订单在超时之后的重试行为。"
  }));
  window.probeSends = [];
  window.probeQueries = [];
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener(){}};
  window.__TAURI_INTERNALS__ = {
    metadata:{currentWindow:{label:"hud-workspace"},currentWebview:{label:"hud-workspace"}},
    transformCallback:()=>1, unregisterCallback(){}, convertFileSrc:s=>s,
    invoke:async (cmd,args)=>{
      if(cmd==="plugin:event|listen") return 1;
      if(cmd==="get_snapshot") throw new Error("offline fixture");
      if(cmd!=="workspace_action") return null;
      const {kind,action:a}=args.action;
      window.probeQueries.push(kind+"."+(a?.kind||""));
      if(kind==="focus_task"&&args.action.task==="old-item")return {projects,room:"r1",items:[{id:"old-item",kind:"task",text:"历史项目",at:1799000000000},...items],members:[],sidebar:{projects,hostname:"HUD · 离线样例"},eventSeq:1};
      if(kind==="snapshot"||kind==="focus_task")return {
        projects,room:"r1",items,members:[],sidebar:{projects,hostname:"HUD · 离线样例"},eventSeq:1
      };
      if(kind==="timeline")return {lanes:[],events:[],counts:{all:0,error:0,relay:0}};
      if(kind==="managed"){
        if(a.kind==="list")return chats;
        if(a.kind==="send")window.probeSends.push({chat:a.chat,count:a.attachments.length,text:a.text});
        const chat=chats.find(x=>x.id===a.chat);
        return {...chat,messages,usage:{known:true,costUsd:.12},eventSeq:1,
          approval:chat.pending?{token:"example",kind:"command",description:"pnpm test checkout --sandbox",allow:true}:null};
      }
      if(kind==="files")return a.kind==="tree"?{entries:[{name:"README.md",dir:false}]}:{text:"资料"};
      if(kind==="diff" && a.kind==="worktree_diff")return {parts:[{
        file:"apps/desktop/src/windows/"+"very-long-file-name-".repeat(8)+".tsx",
        header:"@@ -8 +8 @@",body:"+"+"long_line_".repeat(40)
      }]};
      return [];
    }
  };
}

async function main() {
  const read = name=>fs.readFileSync(path.join(dist,name));
  const entry = read("index.html");
  const assets = fs.readdirSync(path.join(dist,"assets")).filter(n=>n.startsWith("WorkspaceWindow-")).sort();
  const browser = await chromium.launch({channel:"msedge", headless:true});
  try {
    const page = await browser.newPage({locale:"zh-CN",timezoneId:"Asia/Shanghai",serviceWorkers:"block"});
    page.setDefaultTimeout(9000);
    const out={edge:browser.version(),entry:createHash("sha256").update(entry).digest("hex"),assets,viewports:[],errors:[]};
    page.on("pageerror",err=>out.errors.push(err.message));
    await page.route("**/*",route=>{
      const u = new URL(route.request().url());
      const name=u.pathname.slice(1)||"index.html";
      const abs=path.resolve(dist,name);
      return u.origin==="https://hud.local" && abs.startsWith(dist+path.sep) &&
        fs.existsSync(abs) && fs.statSync(abs).isFile()?route.fulfill({path:abs}):route.abort();
    });
    await page.addInitScript(installFixture);
    const find=q=>page.locator(q);
    const ready=()=>page.evaluate(()=>new Promise(ok=>requestAnimationFrame(()=>requestAnimationFrame(()=>ok()))));
    const go=query=>page.goto("https://hud.local/?view=workspace&"+query);
    const tab=async label=>page.getByRole("tab",{name:label,exact:true}).click();
    await go("chat=pay");
    await find(".wb-approval-card").waitFor();
    for(const [width,height] of [[1440,900],[1200,780],[1024,700],[1280,780],[1279,780],[960,650],[959,650],[861,600],[860,600],[720,520]]){
      await page.setViewportSize({width,height});
      await ready();await page.waitForTimeout(130);
      out.viewports.push(await page.evaluate(()=>{
        const box=q=>document.querySelector(q).getBoundingClientRect();
        const stage=box(".wb-conversation"),feed=box(".wb-feed"),allow=box(".wb-btn-allow"),input=box(".wb-composer-card");
        return {viewport:[innerWidth,innerHeight],conversation:Math.round(stage.width),feed:Math.round(feed.height),
          inside:stage.width>0&&feed.height>0&&allow.bottom<=input.top&&input.bottom<=innerHeight&&input.right<=innerWidth};
      }));
    }
    await page.setViewportSize({width:1200,height:780});
    await ready();
    const insp=()=>find('.wb-head-right button').last().click();
    if(!(await find(".wb-inspector").isVisible())) await insp();
    await tab("改动");
    await find(".wb-inspector").getByText("刷新",{exact:true}).click();
    await find(".wb-split pre").waitFor();
    out.diff=await page.evaluate(()=>{
      const rect=q=>document.querySelector(q).getBoundingClientRect();
      const f=rect(".wb-split button"),p=rect(".wb-split pre"),s=rect(".wb-split");
      return {fileHeight:Math.round(f.height),codeHeight:Math.round(p.height),containerHeight:Math.round(s.height),
        overlap:f.left<p.right&&f.right>p.left&&f.top<p.bottom&&f.bottom>p.top,
        visibleCodeHeight:Math.max(0,Math.round(Math.min(s.bottom,p.bottom)-Math.max(p.top,s.top)))};
    });
    const select=async name=>{
      await find(".wb-session-row").filter({hasText:name}).click();
      await find(".wb-composer-card textarea").waitFor();
      await ready();
    };
    const ta=find(".wb-composer-card textarea");
    await select("草稿 A");
    await ta.fill("检查侧栏性能");
    await tab("文件");
    await find(".wb-inspector").getByText("README.md",{exact:true}).click();
    await find(".wb-inspector").getByText("插入到输入框",{exact:true}).click();
    out.draftAfterInsert=await ta.inputValue();await insp();
    await find(".wb-hidden-file").setInputFiles({name:"sample.png",mimeType:"image/png",
      buffer:fs.readFileSync(path.resolve(dist, "../src-tauri/icons/32x32.png"))});
    await find(".wb-draft-images button").first().waitFor();
    await select("草稿 B");
    await ta.fill("检查翻译");
    await find(".wb-send-circle").click();
    await page.waitForFunction(()=>window.probeSends.length===1);
    out.sends=await page.evaluate(()=>window.probeSends);
    await select("草稿 A");
    out.restored={value:await ta.inputValue(),attachments:await find(".wb-draft-images button").allTextContents()};
    await go("task=t2&seq=1");
    await find(".wb-feed").first().waitFor();
    await ready();
    await page.waitForTimeout(180);out.coldTask=await page.evaluate(()=>{
      const target=document.getElementById("workbench-t2");
      if(!target)return {mounted:false};
      const t=target.getBoundingClientRect(),f=target.closest(".wb-feed").getBoundingClientRect();
      return {mounted:true,highlight:target.dataset.highlight,visible:t.bottom>f.top && t.top<f.bottom,
        targetTop:Math.round(t.top),feedTop:Math.round(f.top)};
    });
    await go("task=old-item&seq=2");await page.waitForTimeout(700);out.oldTask=await page.evaluate(()=>({queries:window.probeQueries,mounted:!!document.querySelector('#workbench-old-item')}));
    console.log(JSON.stringify(out,null,2));
    if (out.errors.length)process.exitCode=1;
  }finally{await browser.close()}
}
main().catch(e=>{console.error(e);process.exitCode=1});
