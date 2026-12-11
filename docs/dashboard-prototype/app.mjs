import {keyGroups,engineLabel,modeLabel,points} from './model.mjs';
const $=id=>document.getElementById(id);
let toastTimer;
function notify(message){$('toast').textContent=message;$('toast').hidden=false;clearTimeout(toastTimer);toastTimer=setTimeout(()=>$('toast').hidden=true,6500);}
function expand(open){$('console').classList.toggle('expanded',open);$('details').hidden=!open;$('details-toggle').setAttribute('aria-expanded',String(open));$('details-toggle').innerHTML=open?'Telemetry <span aria-hidden="true">↙</span>':'Telemetry <span aria-hidden="true">↗</span>';}
$('details-toggle').addEventListener('click',()=>expand($('details').hidden));
$('close-details').addEventListener('click',()=>{expand(false);$('details-toggle').focus();});
for(const group of keyGroups){const section=document.createElement('section');section.className='key-group';const title=document.createElement('h3');title.textContent=group.name;section.append(title);for(const [key,description] of group.rows){const row=document.createElement('div');row.className='key-row';const k=document.createElement('kbd');k.textContent=key;const label=document.createElement('span');label.textContent=description;row.append(k,label);section.append(row);}$('key-groups').append(section);}
const svg=$('response-chart');let grid='';for(let i=0;i<=4;i++)grid+=`<line x1="0" y1="${i*35}" x2="800" y2="${i*35}" stroke="#35404b" stroke-width=".6" stroke-dasharray="3 4"/>`;for(let i=0;i<=5;i++)grid+=`<line x1="${i*160}" y1="0" x2="${i*160}" y2="140" stroke="#303942" stroke-width=".5"/>`;
const rpm=[900,900,940,1080,1340,1670,2110,2600,3090,3500,3780,3990,4160,4280,4340,4270,4290,4320,4280,4250,4280,4290,4270,4280];
const throttle=[4,4,4,8,15,23,32,40,44,44,40,36,33,32,32,32,32,32,32,32,32,32,32,32];
svg.innerHTML=`<defs><linearGradient id="fill" x1="0" x2="0" y1="0" y2="1"><stop offset="0" stop-color="#ffb35c" stop-opacity=".15"/><stop offset="1" stop-color="#ffb35c" stop-opacity="0"/></linearGradient></defs>${grid}<polygon points="0,140 ${points(rpm)} 800,140" fill="url(#fill)"/><polyline points="${points(throttle,100)}" fill="none" stroke="#63d9d0" stroke-width="1.5" stroke-dasharray="5 4" vector-effect="non-scaling-stroke"/><polyline points="${points(rpm)}" fill="none" stroke="#ffb35c" stroke-width="2" vector-effect="non-scaling-stroke"/><circle cx="800" cy="${140-4280/8000*140}" r="3" fill="#ffb35c"/>`;
function toggle(id){const button=$(id);const on=button.getAttribute('aria-pressed')!=='true';button.setAttribute('aria-pressed',String(on));button.classList.toggle('active',on);return on;}
$('ignition').addEventListener('click',()=>{const on=toggle('ignition');$('ignition').innerHTML=`<span class="status-dot"></span> Ignition <b>${on?'ON':'OFF'}</b>`;$('run-label').textContent=on?'RUNNING':'IGNITION OFF';notify('Preview state changed. The telemetry is illustrative, not simulated.');});
for(const id of ['dyno','hold'])$(id).addEventListener('click',()=>{toggle(id);$('dyno-mode').textContent=modeLabel($('dyno').getAttribute('aria-pressed')==='true',$('hold').getAttribute('aria-pressed')==='true');});
function releaseStarter(){$('starter').classList.remove('cranking');$('starter').innerHTML='Hold to crank <kbd>S</kbd>';}
$('starter').addEventListener('pointerdown',event=>{if(event.button!==0)return;$('starter').setPointerCapture(event.pointerId);$('starter').classList.add('cranking');$('starter').textContent='Cranking · preview';});
for(const event of ['pointerup','pointercancel','lostpointercapture'])$('starter').addEventListener(event,releaseStarter);
$('starter').addEventListener('keydown',event=>{if(event.key===' '||event.key==='Enter'){event.preventDefault();$('starter').classList.add('cranking');$('starter').textContent='Cranking · preview';}});
$('starter').addEventListener('keyup',releaseStarter);$('starter').addEventListener('blur',releaseStarter);window.addEventListener('blur',releaseStarter);
$('load-engine').addEventListener('click',()=>$('engine-dialog').showModal());
function selectEngine(name){$('engine-name').textContent=name;document.querySelector('.engine-heading p').textContent='Selected in preview only / engine metadata and telemetry are not loaded';notify(`${name} selected for layout preview. Native loading is not connected.`);}
$('choose-engine').addEventListener('click',()=>selectEngine($('engine-choice').value));
$('browse').addEventListener('click',()=>$('engine-file').click());
$('engine-file').addEventListener('change',()=>{const file=$('engine-file').files[0];if(file){if(!file.name.toLowerCase().endsWith('.mr')){notify('Choose an .mr engine script. Nothing has been loaded.');}else{selectEngine(engineLabel(file.name));$('engine-dialog').close();}}$('engine-file').value='';});
