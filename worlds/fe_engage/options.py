"""Archipelago player options for Fire Emblem Engage."""
from dataclasses import dataclass
import re

from Options import Choice, FreeText, NamedRange, Range, Toggle, PerGameCommonOptions, StartInventoryPool
from .catalogue import HAIR_PRESETS


class FabricationBackfill(Toggle):
    """Allow temporary Fabrications in Classic to cover permanent casualties below the mission roster floor."""
    display_name = "Fabrication Backfill"


class DeathLink(Toggle):
    """Share battle defeats with other DeathLink players. Can be overridden in game."""
    display_name = "DeathLink"


class EngageLink(Toggle):
    """Borrow another Engage player's Alear. Requires another Engage slot in the room."""
    display_name = 'EngageLink'
    default = 1


class AlearHairColor(FreeText):
    @classmethod
    def validate_text(cls, text):
        key = text.strip().lower()
        if key in ('', 'native', 'random') or key in HAIR_PRESETS or re.fullmatch(r'#[0-9a-f]{6}', key):
            return
        raise ValueError(f'{cls.display_name}: expected a quoted "#RRGGBB", native, random, '
                         f'or one of {", ".join(HAIR_PRESETS)}.')

    def color(self, channel):
        self.validate_text(self.value)
        key = self.value.strip().lower()
        if key.startswith('#'):
            return int(key[1:], 16)
        if key in HAIR_PRESETS:
            return HAIR_PRESETS[key][channel]
        return key or None


class AlearHairPrimary(AlearHairColor):
    """Set Alear's primary hair color locally and as an EngageLink partner.
    Use a quoted "#RRGGBB", native, random, or a named palette.
    Leave empty for the original behavior. Ordinary Engage uses the Emblem's primary color.
    """
    display_name = 'Alear primary hair color'


class AlearHairSecondary(AlearHairColor):
    """Set Alear's secondary hair color locally and as an EngageLink partner.
    Use a quoted "#RRGGBB", native, random, or a named palette.
    Leave empty for the original behavior. Alear's native split pattern is preserved.
    """
    display_name = 'Alear secondary hair color'

class StartWithTimeCrystal(Toggle):
    """Start with the Draconic Time Crystal instead of finding it. Native use limits still apply."""
    display_name = 'Start with Time Crystal'

class RandomizeClasses(Choice):
    """Randomize non-Alear classes. Generic + Uniques adds gender-matched personal class lines."""
    display_name = 'Randomize character classes'
    option_off = 0
    option_generic = 1
    option_generic_plus_uniques = 2
    default = option_off
    alias_false = alias_no = alias_none = alias_null = alias_disabled = 0
    alias_true = alias_yes = alias_on = alias_enabled = 1

    @classmethod
    def from_text(cls, text):
        return super().from_text({'0': 'off', '1': 'generic', '2': 'generic_plus_uniques', 'generic + uniques': 'generic_plus_uniques'}.get(text.lower(), text))

class RandomizeAlearClass(RandomizeClasses):
    """Seed Alear independently. Generic + Uniques prepares one gender-compatible start for each avatar."""
    display_name = 'Randomize Alear class'

class ClassChangeEligibility(Choice):
    """Choose native class access, every compatible class, or seeded base classes and their promotions."""
    display_name = 'Class change eligibility'
    option_native = 0
    option_unrestricted = 1
    option_restricted = 2
    default = option_native

class RestrictedExtraBaseClasses(Range):
    """Additional base classes per unit in restricted mode. Each draw opens a different promotion family until all eligible families are covered. Further draws add remaining weapon variants. Zero keeps only the seeded line."""
    display_name = 'Restricted extra base classes'
    range_start = 0
    range_end = 99
    default = 5

class RandomizeDlcClasses(Toggle):
    """Allow Enchanter and Mage Cannoneer for new AP recruits after ten distinct story clears.

    Requires Randomize Character Classes, production delivery and the installed Expansion Pass.
    """
    display_name = 'Include DLC classes in later recruit rolls'

class RandomizePersonalSkills(Toggle):
    """Give each permanent unit a seeded personal skill. Temporary allies keep their native skill."""
    display_name = 'Randomize Personal Skills'

class FinalGoal(Choice):
    """Defeat Sombron after unlocking Chapter 26, or end the campaign at a chosen chapter."""
    option_story_clears = 1
    option_clear_through_chapter = 2
    default = option_story_clears

class FinalGoalThreshold(NamedRange):
    """Distinct story clears needed to open Chapter 26. Used only for the Sombron goal."""
    range_start = 1
    range_end = 25
    special_range_names = {'default': 0}
    default = special_range_names['default']

    @classmethod
    def weighted_range(cls, text):
        option = super().weighted_range(text)
        option.random_request = text
        return option

    def for_goal(self, default, maximum, rng):
        request = getattr(self, 'random_request', None)
        if request is None:
            return self.value or default
        low, high = (self.range_start, self.range_end)
        parts = request.split('-')
        if request.startswith('random-range-'):
            low, high = sorted(map(int, parts[-2:]))
            weighting = parts[2] if len(parts) == 5 else ''
        else:
            weighting = parts[1] if len(parts) == 2 else ''
        if low > maximum:
            raise ValueError(f'Final battle threshold range {low}–{high} has no value at or below {maximum}')
        if high <= maximum:
            return self.value
        modes = {'low': 0.0, 'middle': 0.5, 'high': 1.0}
        if weighting in modes:
            fraction = rng.triangular(0.0, 1.0, modes[weighting])
            return min(maximum, low + int(fraction * (maximum - low + 1)))
        return rng.randint(low, maximum)

class VictoryChapter(Range):
    """Clear every story chapter through this chapter. Used only for Clear Through Chapter."""
    display_name = 'Victory Chapter'
    range_start = 1
    range_end = 25
    default = 11

class Shopsanity(Toggle):
    """Adds ten one-time Archipelago purchases to the Somniel weapon and item shops."""
    display_name = 'Shopsanity'

class DivineParalogues(Toggle):
    """Include the seven DLC bracelets and their acquisition checks. Requires the Expansion Pass."""
    display_name = 'Divine Paralogues and DLC Emblems'

class FellXenologue(Toggle):
    """Include the five DLC recruits and six independent Fell Xenologue maps with their clear checks. Requires the Expansion Pass."""
    display_name = 'Fell Xenologue'

@dataclass
class EngageOptions(PerGameCommonOptions):
    fabrication_backfill: FabricationBackfill
    death_link: DeathLink
    alear_hair_primary: AlearHairPrimary
    alear_hair_secondary: AlearHairSecondary
    engage_link: EngageLink
    start_with_time_crystal: StartWithTimeCrystal
    start_inventory_from_pool: StartInventoryPool
    randomize_classes: RandomizeClasses
    class_change_eligibility: ClassChangeEligibility
    restricted_extra_base_classes: RestrictedExtraBaseClasses
    randomize_alear_class: RandomizeAlearClass
    randomize_dlc_classes: RandomizeDlcClasses
    randomize_personal_skills: RandomizePersonalSkills
    final_goal: FinalGoal
    final_goal_threshold: FinalGoalThreshold
    victory_chapter: VictoryChapter
    shopsanity: Shopsanity
    divine_paralogues: DivineParalogues
    fell_xenologue: FellXenologue
