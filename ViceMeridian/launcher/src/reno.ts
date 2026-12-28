import { changePath } from './paths'
import manifest from '../src-tauri/src/reno_files.in?raw'
import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import { isBusyProcess } from './render'

const toggle = [['0','Off'],['1','On']]
const pct = Array.from({length:21}, (_,i)=>[String(i/20),i*5+'%'])
const fields: [string,string,string[][]][] = [
  ['NeuralUplift','Neural rendering',toggle],
  ['NRPasses','Rendering passes',['1','2','3','4'].map(v=>[v,v+'×'])],
  ['NRChainedHistory','Chained history',toggle],
  ['NRFollowInputRes','Follow input resolution',toggle],
  ['NRResolutionScale','Resolution scale',[['0.25','25%'],['0.5','50%'],['0.75','75%'],['1','100%']]],
  ['NRIntensity','Intensity',pct],['NRLookStrength','Look strength',pct],
  ['NRColorStrength','Colour strength',pct],['NRLocalStructure','Local detail',pct],
  ['NRLocalTone','Local tone',pct],['NRSkinStructure','Skin detail',[['-1','Auto'],...pct]],
  ['NRAutoMask','Automatic mask',toggle],
  ['NRStyle','Style',['0','1','2'].map(v=>[v,'Style '+v])],
  ['NRPreset','Model preset',['0','1','2'].map(v=>[v,'Preset '+v])],
]

function installGuide(ready: boolean) {
  const guide = document.createElement('div')
  guide.className = 'reno-guide'
  const steps = document.createElement('ol')
  for (const line of [
    'Close the game. In DLSS Nexus, select ViceMeridianCore.exe beside this launcher and finish installation. Return here without launching the core directly.',
    'Click Finish DLSS Nexus setup below. If you have a separate extracted kit instead, select the folder containing dxgi.dll, renodx-dlss5.addon64 and reshade-shaders.',
    'Launch through Vice Meridian. Press Home, select DLSS-Nexus.ini, check Generic Depth and confirm neural activity in the RenoDX panel.',
  ]) {
    const item = document.createElement('li')
    item.textContent = line
    steps.append(item)
  }
  const details = document.createElement('details')
  const label = document.createElement('summary')
  const tree = document.createElement('pre')
  const files = Array.from(manifest.matchAll(/\("([^"]+)",/g), match => match[1])
  label.textContent = 'Installation files (' + files.length + ') and troubleshooting'
  tree.textContent = 'DLSS-Nexus/   ← Select this folder\n' + files.map(file => '  ' + file + (file === 'DLSS-Nexus.ini' ? ' (created if missing)' : '')).join('\n')
  const help = document.createElement('p')
  help.textContent = 'Missing file? Check for a nested folder and keep the subfolders intact. Version mismatch? Back up your files and use a matching kit in a clean Vice Meridian folder. Repair preserves conflicting files. Setup preserves existing presets and adds missing RenoDX defaults to ReShade.ini.'
  details.append(label, tree, help)
  if (ready) {
    const wrapper = document.createElement('details')
    const heading = document.createElement('summary')
    heading.textContent = 'How to verify or repair'
    wrapper.append(heading, steps, details)
    guide.append(wrapper)
  } else {
    guide.append(steps, details)
  }
  return guide
}

export function mountReno(host:HTMLElement){
  const panel=host.querySelector<HTMLElement>('[data-reno]')
  if(!panel)return
  const note=document.createElement('p')
  note.className='setting-desc'
  note.setAttribute('role','status')
  const controls=document.createElement('div')
  panel.replaceChildren(note,controls)
  async function refresh(edit?:[string,string],source?:string,installed=false){
    if(!panel)return
    const disabled=isBusyProcess()
    controls.inert=true
    note.textContent=(source||installed)?'Checking local files…':'Reading ReShade.ini…'
    try{
      const data=await invoke<Record<string,string>>('reno_settings',{edit:edit??null,source:source??null,installed})
      if(!panel.isConnected)return
      controls.replaceChildren()
      if(data.coreStatus) {
        const found = data.coreStatus === 'select'
        note.textContent = found
          ? 'ReShade needs the core beside this launcher. ' + (disabled ? 'Close the game before switching.' : 'Use the local core to change your saved selection.')
          : 'ViceMeridianCore.exe is missing or linked. Extract the entire Full ZIP into a new folder and open Vice Meridian.exe there.'
        if(found && !disabled) {
          const pair = document.createElement('button')
          pair.className = 'btn sm reno-install'
          pair.textContent = 'Use local ViceMeridianCore.exe'
          pair.onclick = async () => {
            pair.disabled = true
            try {
              if(await changePath('larpExe', data.localCore) && panel.isConnected) await refresh()
            } catch(error) { note.textContent = String(error) }
            finally { pair.disabled = false }
          }
          controls.append(pair)
        }
        controls.append(installGuide(false))
        return
      }
      const ready=data.ready==='1'
      note.textContent = ready
        ? (disabled ? 'Use Home in game. Close the game to edit here.' : 'Home opens RenoDX in game. Changes apply on next launch.')
        : (disabled ? 'Close the game to install ReShade and RenoDX.' : 'Optional local install. The launcher does not download this kit.')
      if ((source || installed) && ready) note.textContent = 'Runtime files verified. Setup complete. ' + note.textContent
      if (ready && data.shared === '1') note.textContent += ' MFG handles frame generation.'
      if (!disabled) {
        const warning = document.createElement('p')
        warning.className = 'setting-desc'
        warning.textContent = 'With MFG, the unsigned nvngx_dlssnr.dll is shared with other RenoDX games on this Windows account. Only use files you trust.'
        const button=document.createElement('button')
        button.className='btn sm reno-install'
        button.textContent=ready?'Verify or repair from folder':'Install ReShade from folder'
        button.disabled=disabled
        button.onclick=async()=>{
          const path=await open({directory:true,multiple:false,title:'Select the extracted folder containing dxgi.dll and renodx-dlss5.addon64'})
          if(path)void refresh(undefined,path)
        }
        controls.append(installGuide(ready),warning)
        if(data.detected === '1') {
          const finish = document.createElement('button')
          finish.className='btn sm reno-install'
          finish.textContent=ready?'Verify installed DLSS Nexus':'Finish DLSS Nexus setup'
          finish.onclick=()=>void refresh(undefined,undefined,true)
          controls.append(finish)
          if(!ready) note.textContent='DLSS Nexus files detected beside the core. Finish setup here without selecting a folder.'
        }
        controls.append(button)
      }
      if(!ready)return
      for(const [key,title,choices] of fields){
        if(!(key in data))continue
        const label=document.createElement('label')
        label.className='reno-field'
        label.textContent=title
        const select=document.createElement('select')
        const current=choices.find(([v])=>Number(v)===Number(data[key]))?.[0]??data[key]
        for(const [v,text] of choices)select.add(new Option(text,v))
        if(!choices.some(([v])=>v===current))select.add(new Option(current,current))
        select.value=current
        select.disabled=disabled||(key==='NRResolutionScale'&&data.NRFollowInputRes==='1')
        select.onchange=()=>{const value=select.value;select.value=current;void refresh([key,value])}
        label.append(select);controls.append(label)
      }
    }catch(error){
      note.textContent = String(error)
      if(!controls.childElementCount) controls.append(installGuide(false))
      if(source || installed) {
        const info = controls.querySelectorAll('details')
        info.forEach(section => { section.open = true })
      }
    }
    finally{controls.inert=false}
  }
  void refresh()
}
