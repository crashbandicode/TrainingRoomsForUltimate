"""Rows for recording, reopening and seeking a session trace across independent native transitions."""
import json, time, sys
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent))
import routes, eggs_menu as egg, smoke_common as common, smoke_trace as tape, menu_steps as menu, editor_hooks as editor
groups={'eggs':egg.HITBOXES,'btt':('game.2','btt_hitboxes')}

def training(ctx):
    cfg=json.loads((Path(ctx.runner.out).parent/'config.json').read_bytes()); card=cfg['card_lineup']
    egg.require(card['staged'] and all(card[k] for k in ('mods_files','arcropolis_config_files','arcropolis_resource_files')),'Incomplete card')
    def network(ctx):
        routes.host_network(ctx,interface=cfg['network_interface'],room=True,ldn_mitm=True,lan_online=False);ctx.call('settings.save',{})
        egg.require(ctx.instance.get('trace_jsonl') and not ctx.call('status').get('running'),'Trace before load required')
    state=routes.parity_training(ctx,room_setup=network)
    routes.tr_settings(ctx,values={'input_record':[int(i in (7,9)) for i in range(16)]});routes.tr_close(ctx)
    routes.measure_gameplay(ctx,actions=['attack']);return common.save(ctx,'admitted',{'stage':state['stage'],'sha':ctx.runner.plan['target']['plugin']['nro_sha256']})

def memory(ctx):
    sym=json.loads(Path(__file__).with_name('symbols.json').read_bytes()); mods=ctx.call('modules.list')['modules'];[plugin]=[m for m in mods if m.get('build_id','').lower()==sym['plugin_build_id']]; [main]=[m for m in mods if m['name']=='main']
    def read(key,size):
        pc=hex(int(main['base'],16)+0x206ae10);addr=hex(int(plugin['base'],16)+sym[key]);r=ctx.call('tracepoint.arm',{'address':pc,'registers':['pc'],'memory_address':addr,'memory_size':size,'timeout_ms':4500});ident=r['id'];end=time.monotonic()+5
        while r['state']=='armed' and time.monotonic()<end:
            time.sleep(.08);r=ctx.call('tracepoint.status');egg.require(r['id']==ident,'Unexpected tracepoint owner')
        egg.require(r['state']=='captured' and not r['memory']['error'] and r['registers']['pc']==pc,'Guest sample missing: '+str(r['state']));raw=bytes.fromhex(r['memory']['hex']);egg.require(len(raw)==size,'Incomplete sample');return int.from_bytes(raw,'little')
    a=read('practice',8);s=read('status',4);n=read('captured',4);serial=read('serial',8)>>32;b=read('practice',8)
    egg.require(a==b and s==read('status',4),'Practice changed while reading')
    return {'scene_word':a,'session_id':a if a&7 in (1,2) else None,'practice_generation':a>>11,'trace_epoch':s>>3,'trace_phase':s&7,'record_serial':serial,'last_sample_count':n}

def state(ctx):
    obs=routes.native_state(ctx,fresh=('scene','fighters'),cap=8);body=obs['fighters'][0]
    return dict(memory(ctx),stage=obs['stage'],p1_kind=body['kind'],cpu_kind=obs['fighters'][1]['kind'],p1=body,boot=editor.state(ctx,'ssbu.ui')['boot'])

def choices(ctx,game):
    egg.focus(ctx,*groups[game],'btt_record_trace');m=menu.go_menu(ctx);actions=[];n=int(m.values['list.count'])
    egg.require(1<=n<=16 and int(m.values['list.index'])==0,'Could not enumerate Hitboxes')
    for i in range(n):
        egg.require(int(m.values['list.index'])==i,'Skipped a menu row');actions.append(m.values['action'])
        if i+1<n:m=menu.press(ctx,'main-menu-down',m)
    return actions

def seek(ctx,tag,cue,*,choose=False):
    active=tape.first_active(ctx)['first_active'];cue(tag+' active');held=str(ctx.shot(tag+'-active'))
    ctx.press('left',38);blank=tape.wait_timeline_change(ctx,active,tag+'-left');cue(tag+' previous frame')
    ctx.press('right',38);again=tape.wait_timeline_change(ctx,blank,tag+'-right');cue(tag+' back at hit')
    if choose:ctx.press('a',65)
    result={'active':held,'previous':blank['still'],'revisit':again['still'],'returned_same_cells':(again['current'],again['active'])==(active['current'],active['active']),'state':memory(ctx)}
    tape.close_review(ctx);return result

def record(ctx,game,tag,cue):
    before=state(ctx);egg.select(ctx,*groups[game],'btt_record_trace');io=routes.BridgePickerIO(ctx)
    try:
        closed=routes._wait_tr_menu(io,time.monotonic()+8,opened=False);routes._wait_training_owner(io,closed,time.monotonic()+8,'native')
    finally:io.cursor.close()
    body=routes.fenced_positions(ctx,entries=(0,))['positions'][0];egg.descend_platform(ctx,body)
    ctx.play('record-start');ctx.press(routes.gameplay_button(ctx,'attack'),133);time.sleep(.255);ctx.play('record-stop')
    captured=seek(ctx,tag,cue,choose=(tag=='first'));return {'before':before,'capture':captured}

def inspect(ctx,game,tag,cue):
    actions=choices(ctx,game);cue(tag+' Hitboxes');shot=str(ctx.shot(tag+'-menu'));out={'actions':actions,'menu':shot,'state':memory(ctx)}
    if 'btt_review_trace' in actions:
        egg.select(ctx,*groups[game],'btt_review_trace');out['seek']=seek(ctx,tag,cue)
    else:routes.tr_close(ctx)
    return out

def control(ctx,game):
    data={};tag='first' if game=='eggs' else 'replacement'
    with common.take(ctx,tag+'-trace',data,cap=145) as cue:
        data['record']=record(ctx,game,tag,cue);data['reopen']=inspect(ctx,game,tag+'-reopen',cue)
    return common.save(ctx,'observation',data)

def trigger(ctx,change,game):
    data={}
    if change!='exit':
        with common.take(ctx,change+'-before',data,cap=120) as cue:data['new_trace']=record(ctx,game,change+'-source',cue)
    data['before']=state(ctx)
    if change=='exit':
        routes.back_to_main(ctx,solo_room=True);top=editor.state(ctx,'ssbu.ui',{'screen':'main_menu','screen.layer':'top'});data['top']=top['boot'];ctx.shot('between-sessions')
        routes.reach_training(ctx,p1='Pikachu',cpu='Link',stage='Battlefield',cap=245)
    elif change=='stage':routes.tr_change_stage(ctx,'Final Destination',cap=150)
    else:routes.set_player(ctx,'Mario',cap=90)
    routes.expect_fighters(ctx,p1='Mario' if change=='fighter' else 'Pikachu',cpu='Link');data['after']=state(ctx)
    egg.require(data['before']['boot']==data['after']['boot'],'Game rebooted');common.save(ctx,'boundary',data)
    for g in (game,'btt' if game=='eggs' else 'eggs'):
        take={}
        with common.take(ctx,change+'-'+g,take,cap=150) as cue:take['menu_and_seek']=inspect(ctx,g,change+'-'+g,cue)
        data[g]=take;common.save(ctx,'observation',data)
    return data

def top(ctx):
    routes.back_to_main(ctx,solo_room=True);s=editor.state(ctx,'ssbu.ui',{'screen':'main_menu','screen.layer':'top'});ctx.shot('top-main');return common.save(ctx,'top-main',{'boot':s['boot'],'layer':s['values']['screen.layer']})
