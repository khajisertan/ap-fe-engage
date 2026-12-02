"""Portable counterpart of campaign-core start_policy; verified by parity witnesses."""
import hashlib
from functools import lru_cache

def _key(seed,purpose):
    return hashlib.sha256(f'FEEngageStart1\0{seed}\0{purpose}'.encode()).hexdigest()
def _choice(seed,pid,purpose,count):
    if not count: raise ValueError('Empty eligible class/Emblem pool')
    h=hashlib.sha256(b'FEEngagePH06\0')
    for field in (seed,pid,purpose):
        b=field.encode();h.update(len(b).to_bytes(4,'big'));h.update(b)
    return int.from_bytes(h.digest()[:8],'big')%count

def _compatible(job,person):
    flags=job['flags']
    if person['code'] is None:return flags&20==0
    return flags&({1:4,2:16}.get(person['gender'],20))==0

def _plan(seed,index,person,options,c,forced=None,unique_classes=None):
    jobs={j['id']:j for j in c['classes']};native=jobs[person['native_class']];pid=person['id']
    random=options['randomize_alear'] if person['code'] is None else options['randomize_characters']
    generic=[j for j in c['classes'] if j['tier']==0 and j['randomizable'] and _compatible(j,person)]
    def choose(pool,purpose):
        pool=sorted({j['id']:j for j in pool}.values(),key=lambda j:j['id'])
        return pool[_choice(seed,pid,purpose,len(pool))]
    if forced is not None:
        if not random or (forced not in {j['id'] for j in generic} and forced not in (unique_classes or {})):raise ValueError('Ineligible forced starter class')
        base=jobs[forced]
    elif random:
        uniques = [j for j in c['classes'] if person['code'] is not None
                   and (unique_classes or {}).get(j['id']) == person['gender']]
        base=choose(generic + uniques,'base-class-v1')
    elif native['tier']==0:base=native
    else:
        parents=[jobs[j] for j in native['base_classes'] if _compatible(jobs[j],person)]
        base=choose(parents or [j for j in generic if set(j['weapons'])&set(native['weapons'])],'native-demotion-v1')
    if base['max_level']>20:promoted=None
    elif not random and native['tier']>0:promoted=native
    else:promoted=choose([jobs[j] for j in base['promotions'] if _compatible(jobs[j],person)],'promotion-v1')
    weapons=[int(k) for k,v in base['weapons'].items() if v==1]
    choices=sorted(int(k) for k,v in base['weapons'].items() if v>=2)
    for n in range(max(base['weapons'].values(),default=1)-1):
        weapons.append(choices.pop(_choice(seed,pid,f"weapon-v1:{base['id']}:{n}",len(choices))))
    weapons.sort(key=lambda k:(k==7,k))
    return dict(catalogue_version=c['catalogue_version'],receipt_index=index,pid=pid,base_class=base['id'],promoted_class=promoted['id'] if promoted else None,**{'class':base['id']},effective_level=1,displayed_level=1,internal_level=0,selected_weapon_mask=sum(1<<k for k in weapons),kit=[c['starter_items'][str(k)] for k in weapons]+['IID_傷薬'])

def roles(plan,policy,alear):
    has=lambda kinds:any(plan['selected_weapon_mask']&(1<<k) for k in kinds)
    return int(plan['class'] not in policy['physical_excluded_classes'] and has(policy['physical_kinds']))|int(has(policy['magical_kinds']))*2|int(has(policy['melee_kinds']))*4|int(plan['pid']!=alear and bool(plan['selected_weapon_mask']&(1<<policy['staff_kind'])))*8

def generate(seed,options,c,policy,budget=None,unique_classes=None):
    if not seed or len(seed.encode())>256 or any(ord(ch)<32 or ord(ch)==127 for ch in seed):raise ValueError('Invalid starter seed')
    budget=policy['random_retries'] if budget is None else budget
    people={p['id']:p for p in c['characters']};alear=next(p['id'] for p in c['characters'] if p['code'] is None)
    pool=[p['id'] for p in c['characters'] if p['code'] is not None]
    ordered=lambda salt:sorted(pool,key=lambda pid:(_key(salt,pid),pid))
    emblem_pool=sorted(e['id'] for e in c['emblems'] if e['adapter']=='god-pool')
    emblem=emblem_pool[_choice(seed,'starting-emblem','equippable-v1',len(emblem_pool))]
    role=lambda p:roles(p,policy,alear)
    for attempt in range(budget):
        salt=_key(seed,f'attempt:{attempt}');ids=[alear]+ordered(salt)[:3]
        available_uniques = unique_classes if options.get('include_uniques') else None
        plans = []
        for i, pid in enumerate(ids):
            plan = _plan(salt, i, people[pid], options, c, unique_classes=available_uniques)
            plans.append(plan)
            if available_uniques and plan['base_class'] in available_uniques:
                available_uniques = None
        mask=0
        for p in plans:mask|=role(p)
        if mask==15 and sum(p['class']==policy['martial_monk_class'] for p in plans)<=policy['max_martial_monks']:return dict(characters=plans,emblems=[emblem],method='random-retry',attempt=attempt)
    salt=_key(seed,'fallback')
    def candidates(pid):
        person=people[pid];random=options['randomize_alear'] if pid==alear else options['randomize_characters']
        plans=[_plan(salt,0 if pid==alear else 1,person,options,c,j['id']) for j in c['classes'] if j['tier']==0 and j['randomizable'] and _compatible(j,person)] if random else [_plan(salt,0 if pid==alear else 1,person,options,c)]
        return sorted(plans,key=lambda p:(-role(p),_key(salt,f"{p['pid']}:{p['class']}"),p['class']))
    alear_plans=candidates(alear);groups=[candidates(pid) for pid in ordered(salt)]
    groups.sort(key=lambda ps:(-max(role(p) for p in ps),_key(salt,ps[0]['pid']),ps[0]['pid']))
    @lru_cache(None)
    def search(i,left,mask,monks):
        if monks>policy['max_martial_monks']:return None
        if not left:return () if mask==15 else None
        if len(groups)-i<left:return None
        union=mask
        for ps in groups[i:]:
            for p in ps:union|=role(p)
        if union!=15:return None
        for n,p in enumerate(groups[i]):
            next_monks=monks+int(p['class']==policy['martial_monk_class'])
            if next_monks>policy['max_martial_monks']:continue
            rest=search(i+1,left-1,mask|role(p),next_monks)
            if rest is not None:return ((i,n),)+rest
        return search(i+1,left,mask,monks)
    for a in alear_plans:
        selected=search(0,3,role(a),int(a['class']==policy['martial_monk_class']))
        if selected is not None:
            plans=[a]+[groups[i][n] for i,n in selected]
            plans=[dict(p,receipt_index=i) for i,p in enumerate(plans)]
            return dict(characters=plans,emblems=[emblem],method='role-first-fallback',attempt=budget)
    raise ValueError('Starting-party guarantees cannot be satisfied by the enabled character/class pool')


def avatar_starts(seed, selection, options, catalogue, policy, uniques):
    alear, *companions = selection['characters']
    person = next(p for p in catalogue['characters'] if p['id'] == alear['pid'])
    companion_roles = 0
    for plan in companions:
        companion_roles |= roles(plan, policy, alear['pid'])
    unique_taken = options.get('include_uniques', False) and any(p['base_class'] in uniques for p in companions)
    monks = sum(p['class'] == policy['martial_monk_class'] for p in companions)
    results = {}
    for gender in (1, 2):
        allowed = {jid: g for jid, g in uniques.items() if g == gender and not unique_taken}
        candidates = []
        for job in sorted(catalogue['classes'], key=lambda j: j['id']):
            if job['id'] not in allowed and not (job['tier'] == 0 and job['randomizable'] and _compatible(job, person)):
                continue
            plan = _plan(seed, 0, person, options, catalogue, forced=job['id'], unique_classes=allowed)
            if monks + (job['id'] == policy['martial_monk_class']) <= policy['max_martial_monks'] and (
                    companion_roles | roles(plan, policy, alear['pid'])) == 15:
                candidates.append(plan)
        results[gender] = candidates[_choice(seed, alear['pid'], f'avatar-start-v1:{gender}', len(candidates))]
    return results
