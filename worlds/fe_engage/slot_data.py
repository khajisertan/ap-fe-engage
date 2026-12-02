"""Resolve the slot data shared by the APWorld and game client."""
from .contract_digest import VERSION as CURRENT_CONTRACT_VERSION, current as current_contract_digest
from .options import ClassChangeEligibility


def build_slot_data(self):
    selection = self.production_start
    scope = 'campaign'
    if self.options.fell_xenologue.value:
        scope += '-xenologue'
    if self.options.divine_paralogues.value:
        scope += '-divine'
    if self.options.shopsanity.value:
        scope += '-shopsanity'
    peers = [self.partner_start(slot) for slot in self.link_partners()]
    hair = self.hair_colors()
    eligibility = {}
    mode = self.options.class_change_eligibility
    if mode.value == ClassChangeEligibility.option_unrestricted:
        eligibility['class_change_eligibility'] = 'unrestricted'
    elif mode.value == ClassChangeEligibility.option_restricted:
        eligibility['class_change_eligibility'] = {'restricted': self.options.restricted_extra_base_classes.value}
    personal_skills = {'randomize_personal_skills': True} if self.options.randomize_personal_skills.value else {}
    return {**eligibility, **personal_skills, **({'avatar_classes': [self.avatar_starts[g]['base_class'] for g in (1, 2)]} if self.avatar_starts else {}), **({'fabrication_backfill': True} if self.options.fabrication_backfill.value else {}), **({'death_link': True} if self.options.death_link.value else {}), **({'engagelink_partners': peers} if peers else {}), **({'alear_hair': hair} if hair else {}), 'contract_version': CURRENT_CONTRACT_VERSION, 'catalogue_version': 2, 'catalogue_sha256': current_contract_digest(), 'scope': scope, 'class_seed': self.delivery_class_seed, 'class_options': self.class_options, 'stat_policy': 'personal-class-rounded-v1', 'starting_characters': [p['pid'] for p in selection['characters']], 'starting_emblems': selection['emblems'], 'goal': self.final_goal, **({'randomize_dlc_classes': True} if self.options.randomize_dlc_classes.value else {})}

