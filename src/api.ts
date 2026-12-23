import { invoke } from '@tauri-apps/api/core'
export async function call(command:string,args?:Record<string,unknown>):Promise<any>{
 return invoke(command,args)
}
