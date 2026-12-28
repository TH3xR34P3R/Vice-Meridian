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
    'Close the game. Extract the matching DLSS-Nexus kit with ReShade and RenoDX to a separate folder. The ReShade installer alone is incomplete.',
    'Open the extracted folder until you see dxgi.dll, renodx-dlss5.addon64, DLSS-Nexus.ini and reshade-shaders together. Include nvngx_dlssnr.dll unless the matching runtime is already installed.',
    'Select that folder using the button below. Wait for “Installation verified”, then launch the game and press Home to open ReShade.',
  ]) {
    const item = document.createElement('li')
    item.textContent = line
    steps.append(item)
  }
  const details = document.createElement('details')
  const label = document.createElement('summary')
  const tree = document.createElement('pre')
  const files = Array.from(manifest.matchAll(/\("([^"]+)",/g), match => match[1])
  label.textContent = 'Required files (' + files.length + ') and troubleshooting'
  tree.textContent = 'DLSS-Nexus/   ← Select this folder\n' + files.map(file => '  ' + file).join('\n')
  const help = document.createElement('p')
  help.textContent = 'Missing file? Check for a nested folder and keep the subfolders intact. Version mismatch? Back up your files and use a matching kit in a clean Vice Meridian folder. Repair preserves conflicting files. The launcher creates ReShade.ini if absent.'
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
  async function refresh(edit?:[string,string],source?:string){
    if(!panel)return
    const disabled=isBusyProcess()
    controls.inert=true
    note.textContent=source?'Checking local files…':'Reading ReShade.ini…'
    try{
      const data=await invoke<Record<string,string>>('reno_settings',{edit:edit??null,source:source??null})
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
      if (source && ready) note.textContent = 'Installation verified. ' + note.textContent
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
          const path=await open({directory:true,multiple:false,title:'Select the extracted folder containing dxgi.dll and DLSS-Nexus.ini'})
          if(path)void refresh(undefined,path)
        }
        controls.append(installGuide(ready),warning,button)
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
      if(source) {
        const info = controls.querySelectorAll('details')
        info.forEach(section => { section.open = true })
      }
    }
    finally{controls.inert=false}
  }
  void refresh()
}
