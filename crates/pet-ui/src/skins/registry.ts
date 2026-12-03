import { AETHER_FOX_SKIN } from "./aetherFox";
import { JP_SCHOOLGIRL_SKIN } from "./jpSchoolgirl";
import { PetSkinDefinition, PetSkinId } from "./types";

export const PET_SKINS: readonly PetSkinDefinition[] = [
  AETHER_FOX_SKIN,
  JP_SCHOOLGIRL_SKIN,
];

export const DEFAULT_PET_SKIN_ID: PetSkinId = "aether-fox";
export const PET_SKIN_STORAGE_KEY = "aetherpet_skin_v1";

export function isValidPetSkinId(id: string | null | undefined): id is PetSkinId {
  return PET_SKINS.some((s) => s.id === id);
}

export function getPetSkin(id?: string | null): PetSkinDefinition {
  return PET_SKINS.find((s) => s.id === id) ?? AETHER_FOX_SKIN;
}
