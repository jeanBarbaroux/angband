// SPDX-License-Identifier: GPL-2.0-or-later
// Firmware Angband pour Moonlander : Vial, plus les couleurs par couche, le changement de
// couche depuis le PC et les touches « action Angband ». Protocole : voir la conception
// docs/superpowers/specs/2026-12-23-clavier-design.md.

#include QMK_KEYBOARD_H
#include "raw_hid.h"
#include "eeconfig.h"
#include "lib/lib8tion/lib8tion.h"

#define ANGBAND_REQUEST 0x50
#define ANGBAND_EVENT 0x51
#define ANGBAND_VERSION 1
#define ANGBAND_ACTIONS 32
#define COLORS_PER_PACKET 8

enum { CMD_HELLO, CMD_GET_LAYER, CMD_SET_LAYER, CMD_GET_COLORS, CMD_SET_COLORS, CMD_SAVE_COLORS, CMD_TINT };
enum { EVT_LAYER = 1, EVT_ACTION = 2 };

typedef struct PACKED {
    uint8_t h, s, v;
} color_t;

static color_t colors[DYNAMIC_KEYMAP_LAYER_COUNT][RGB_MATRIX_LED_COUNT];
_Static_assert(sizeof(colors) == EECONFIG_USER_DATA_SIZE, "EECONFIG_USER_DATA_SIZE ne correspond pas aux couleurs");

static color_t tint = {0};

// clang-format off
const uint16_t PROGMEM keymaps[][MATRIX_ROWS][MATRIX_COLS] = {
    [0] = LAYOUT_moonlander(
        KC_EQL,  KC_1,    KC_2,    KC_3,    KC_4,    KC_5,    KC_LEFT,  KC_RGHT, KC_6,    KC_7,    KC_8,    KC_9,    KC_0,    KC_MINS,
        KC_TAB,  KC_Q,    KC_W,    KC_E,    KC_R,    KC_T,    TG(1),    TG(1),   KC_Y,    KC_U,    KC_I,    KC_O,    KC_P,    KC_BSLS,
        KC_CAPS, KC_A,    KC_S,    KC_D,    KC_F,    KC_G,    KC_HYPR,  KC_MEH,  KC_H,    KC_J,    KC_K,    KC_L,    KC_SCLN, KC_QUOT,
        KC_LSFT, KC_Z,    KC_X,    KC_C,    KC_V,    KC_B,                       KC_N,    KC_M,    KC_COMM, KC_DOT,  KC_SLSH, KC_RSFT,
        KC_LCTL, KC_GRV,  KC_NUBS, KC_LEFT, KC_RGHT,     KC_LALT,         KC_ESC,         KC_UP,   KC_DOWN, KC_LBRC, KC_RBRC, MO(1),
                                       KC_SPC, KC_BSPC, KC_LGUI,         KC_RALT, KC_TAB, KC_ENT
    ),
    [1] = LAYOUT_moonlander(
        KC_ESC,  KC_F1,   KC_F2,   KC_F3,   KC_F4,   KC_F5,   _______,  _______, KC_F6,   KC_F7,   KC_F8,   KC_F9,   KC_F10,  KC_F11,
        _______, _______, _______, _______, _______, _______, _______,  _______, KC_PGUP, KC_HOME, KC_UP,   KC_END,  _______, KC_F12,
        _______, _______, _______, _______, _______, _______, _______,  _______, KC_PGDN, KC_LEFT, KC_DOWN, KC_RGHT, _______, _______,
        _______, _______, _______, _______, _______, _______,                    _______, KC_MPRV, KC_MPLY, KC_MNXT, _______, _______,
        _______, _______, _______, _______, _______,     _______,         _______,        KC_VOLD, KC_VOLU, KC_MUTE, _______, _______,
                                       _______, KC_DEL, _______,         _______, _______, _______
    ),
};
// clang-format on

// --- Événements vers le PC ---------------------------------------------------
// Envoyés hors du traitement des demandes, qui utilise le même canal.

static uint8_t last_layer = 0xFF;
static uint8_t queue[8][2];
static uint8_t queue_len = 0;

static void send_event(uint8_t kind, uint8_t a, uint8_t b) {
    uint8_t packet[32] = {ANGBAND_EVENT, kind, a, b};
    raw_hid_send(packet, sizeof(packet));
}

void housekeeping_task_user(void) {
    uint8_t layer = get_highest_layer(layer_state | default_layer_state);
    if (layer != last_layer) {
        last_layer = layer;
        send_event(EVT_LAYER, layer, 0);
    }
    for (uint8_t i = 0; i < queue_len; i++) {
        send_event(EVT_ACTION, queue[i][0], queue[i][1]);
    }
    queue_len = 0;
}

bool process_record_user(uint16_t keycode, keyrecord_t *record) {
    if (keycode >= QK_USER_0 && keycode < QK_USER_0 + ANGBAND_ACTIONS) {
        if (queue_len < ARRAY_SIZE(queue)) {
            queue[queue_len][0] = keycode - QK_USER_0;
            queue[queue_len][1] = record->event.pressed;
            queue_len++;
        }
        return false;
    }
    return true;
}

// --- Demandes du PC ----------------------------------------------------------

// Couche, première LED et nombre valides ?
static bool valid_span(const uint8_t *args) {
    return args[0] < DYNAMIC_KEYMAP_LAYER_COUNT && args[2] <= COLORS_PER_PACKET && args[1] + args[2] <= RGB_MATRIX_LED_COUNT;
}

void raw_hid_receive_kb(uint8_t *data, uint8_t length) {
    uint8_t *args = &data[2];
    if (data[0] != ANGBAND_REQUEST || length != 32) {
        data[0] = 0xFF;
        return;
    }
    switch (data[1]) {
        case CMD_HELLO:
            args[0] = ANGBAND_VERSION;
            args[1] = DYNAMIC_KEYMAP_LAYER_COUNT;
            args[2] = RGB_MATRIX_LED_COUNT;
            args[3] = 'A';
            args[4] = 'N';
            args[5] = 'G';
            last_layer = 0xFF; // renvoie la couche active
            return;
        case CMD_GET_LAYER:
            args[0] = get_highest_layer(layer_state | default_layer_state);
            return;
        case CMD_SET_LAYER:
            if (args[0] < DYNAMIC_KEYMAP_LAYER_COUNT) {
                layer_move(args[0]);
                return;
            }
            break;
        case CMD_GET_COLORS:
            if (valid_span(args)) {
                memcpy(&args[3], &colors[args[0]][args[1]], args[2] * sizeof(color_t));
                return;
            }
            break;
        case CMD_SET_COLORS:
            if (valid_span(args)) {
                memcpy(&colors[args[0]][args[1]], &args[3], args[2] * sizeof(color_t));
                return;
            }
            break;
        case CMD_SAVE_COLORS:
            if (args[0] < DYNAMIC_KEYMAP_LAYER_COUNT) {
                eeconfig_update_user_datablock(colors[args[0]], args[0] * sizeof(colors[0]), sizeof(colors[0]));
                return;
            }
            break;
        case CMD_TINT:
            tint = (color_t){args[0], args[1], args[2]};
            return;
    }
    data[0] = 0xFF;
}

// --- Couleurs ----------------------------------------------------------------

void keyboard_post_init_user(void) {
    eeconfig_read_user_datablock(colors, 0, sizeof(colors));
}

static bool is_set(color_t c) {
    return c.h || c.s || c.v;
}

bool rgb_matrix_indicators_advanced_user(uint8_t led_min, uint8_t led_max) {
    if (rgb_matrix_get_flags() == LED_FLAG_NONE || keyboard_config.disable_layer_led) {
        return true;
    }
    uint8_t layer = get_highest_layer(layer_state | default_layer_state);
    if (layer >= DYNAMIC_KEYMAP_LAYER_COUNT) {
        return true;
    }
    for (uint8_t i = led_min; i < led_max && i < RGB_MATRIX_LED_COUNT; i++) {
        color_t c = is_set(colors[layer][i]) ? colors[layer][i] : tint;
        if (!is_set(c)) {
            continue; // l'animation reste visible
        }
        // La luminosité générale s'applique aussi à ces couleurs.
        rgb_t rgb = hsv_to_rgb((hsv_t){c.h, c.s, scale8(c.v, rgb_matrix_get_val())});
        rgb_matrix_set_color(i, rgb.r, rgb.g, rgb.b);
    }
    return true;
}
