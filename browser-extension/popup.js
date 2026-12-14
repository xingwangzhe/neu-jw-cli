"use strict";

const api=globalThis.browser??globalThis.chrome;
const button=document.getElementById("sync");
const status=document.getElementById("status");

button.addEventListener("click",async ()=>{
  button.disabled=true;
  try{
    const [tab]=await api.tabs.query({active:true,currentWindow:true});
    const target=new URL(tab?.url??"about:blank");
    const token=/^#neu-jw=([a-f0-9]{64})$/u.exec(target.hash)?.[1];
    if(target.protocol!=="http:"||target.hostname!=="127.0.0.1"||!target.port||
       target.pathname!=="/"||target.username||target.password||target.search||!token){
      status.textContent="先在终端运行 neu-jw login，并切到它打开的同步页。";
      return;
    }
    // Restrict the query and the returned data to the exact official host.
    const domain="jwxt.neu.edu.cn";
    const cookies=(await api.cookies.getAll({domain,storeId:tab.cookieStoreId}))
      .filter(c=>c.domain.replace(/^\./u,"")===domain&&!c.partitionKey&&!c.firstPartyDomain)
      .map(c=>({name:c.name,value:c.value,domain:c.domain,path:c.path,expires:c.expirationDate??-1}));
    if(!cookies.length){
      status.textContent="当前浏览器或容器还没登录教务。请先登录再重试。";
      return;
    }
    status.textContent="正在验证会话…";
    const res=await fetch(target.origin+"/session",{
      method:"POST",redirect:"error",signal:AbortSignal.timeout(35000),
      headers:{"Content-Type":"application/json",Authorization:"Bearer "+token},
      body:JSON.stringify({cookies}),
    });
    status.textContent=res.ok?"会话已同步，可以回终端查询。":
      "同步失败。请检查学校登录状态，再运行 neu-jw login。";
  }catch{
    status.textContent="无法联系本机 CLI。请重新运行 neu-jw login。";
  }finally{button.disabled=false;}
});
