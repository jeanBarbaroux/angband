// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once

#define VIAL_KEYBOARD_UID {0x28, 0x50, 0xA7, 0x45, 0x62, 0xCD, 0x83, 0x1B}

// Déverrouillage : maintenir les touches « 2 » et « 4 » de la main gauche.
#define VIAL_UNLOCK_COMBO_ROWS { 0, 0 }
#define VIAL_UNLOCK_COMBO_COLS { 2, 4 }

#undef DYNAMIC_KEYMAP_LAYER_COUNT
#define DYNAMIC_KEYMAP_LAYER_COUNT 16
#define DYNAMIC_KEYMAP_MACRO_COUNT 32
#define DYNAMIC_KEYMAP_MACRO_EEPROM_SIZE 4096

// Couleurs : 16 couches x 72 LED x 3 octets.
#define EECONFIG_USER_DATA_SIZE 3456
