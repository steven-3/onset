#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int send_vk(WORD vk, int extended, int key_up) {
    INPUT in;
    ZeroMemory(&in, sizeof(in));
    in.type = INPUT_KEYBOARD;
    in.ki.wVk = vk;
    in.ki.wScan = (WORD)MapVirtualKeyW(vk, MAPVK_VK_TO_VSC);
    in.ki.dwFlags = (extended ? KEYEVENTF_EXTENDEDKEY : 0) | (key_up ? KEYEVENTF_KEYUP : 0);
    UINT sent = SendInput(1, &in, sizeof(INPUT));
    DWORD err = sent == 0 ? GetLastError() : 0;
    fprintf(stdout, "SendInput vk=0x%02x ext=%d up=%d -> sent=%u err=%lu\n",
            vk, extended, key_up, sent, err);
    fflush(stdout);
    return sent == 1 ? 0 : 1;
}

/*
 * Test-only Windows helper for Step 6 (hotkey-watch.exe and Onset.exe).
 * Sends synthetic keyboard events via Win32 SendInput.
 */
int main(int argc, char **argv) {
    int combo = 0;
    int interactive = 0;
    int up_only = 0;
    unsigned long hold_ms = 150;
    unsigned long delay_ms = 0;

    for (int i = 1; i < argc; ++i) {
        if (strcmp(argv[i], "--rctrl") == 0) {
            combo = 0;
        } else if (strcmp(argv[i], "--combo") == 0) {
            combo = 1;
        } else if (strcmp(argv[i], "--interactive") == 0) {
            interactive = 1;
        } else if (strcmp(argv[i], "--up-only") == 0) {
            up_only = 1;
        } else if (strcmp(argv[i], "--hold-ms") == 0 && i + 1 < argc) {
            hold_ms = strtoul(argv[++i], NULL, 10);
        } else if (strcmp(argv[i], "--delay-ms") == 0 && i + 1 < argc) {
            delay_ms = strtoul(argv[++i], NULL, 10);
        } else {
            fprintf(
                stderr,
                "usage: send-key.exe [--rctrl | --combo] [--hold-ms N] [--delay-ms N] [--interactive] [--up-only]\n"
            );
            return 2;
        }
    }

    if (delay_ms > 0) {
        Sleep(delay_ms);
    }

    int rc = 0;
    if (interactive) {
        fprintf(stdout, "SEND_KEY_READY\n");
        fflush(stdout);
        char buf[64];
        int key_down = 0;
        /* The key DOWN and UP send. "KEY F8" changes it. */
        WORD vk = VK_RCONTROL;
        int extended = 1;
        while (fgets(buf, sizeof(buf), stdin) != NULL) {
            if (strncmp(buf, "KEY F", 5) == 0) {
                vk = (WORD)(VK_F1 + atoi(buf + 5) - 1);
                extended = 0;
                fprintf(stdout, "KEY_SET vk=0x%02x\n", vk);
                fflush(stdout);
            } else if (strncmp(buf, "KEY RCTRL", 9) == 0) {
                vk = VK_RCONTROL;
                extended = 1;
                fprintf(stdout, "KEY_SET vk=0x%02x\n", vk);
                fflush(stdout);
            } else if (strncmp(buf, "DOWN", 4) == 0) {
                int r = send_vk(vk, extended, 0);
                rc |= r;
                if (r == 0) {
                    key_down = 1;
                }
                fprintf(stdout, "KEY_DOWN rc=%d tick=%llu\n", r, (unsigned long long)GetTickCount64());
                fflush(stdout);
            } else if (strncmp(buf, "UP", 2) == 0) {
                int r = send_vk(vk, extended, 1);
                rc |= r;
                key_down = 0;
                fprintf(stdout, "KEY_UP rc=%d tick=%llu\n", r, (unsigned long long)GetTickCount64());
                fflush(stdout);
            } else if (strncmp(buf, "ESC", 3) == 0) {
                int r = send_vk(VK_ESCAPE, 0, 0);
                Sleep(40);
                r |= send_vk(VK_ESCAPE, 0, 1);
                rc |= r;
                fprintf(stdout, "KEY_ESC rc=%d tick=%llu\n", r, (unsigned long long)GetTickCount64());
                fflush(stdout);
            } else if (strncmp(buf, "QUIT", 4) == 0) {
                break;
            }
        }
        if (key_down) {
            send_vk(vk, extended, 1);
        }
        return rc;
    }

    if (!combo) {
        if (up_only) {
            rc |= send_vk(VK_RCONTROL, 1, 1);
            return rc;
        }
        rc |= send_vk(VK_RCONTROL, 1, 0);
        Sleep(hold_ms);
        rc |= send_vk(VK_RCONTROL, 1, 1);
    } else {
        /* Control+Option+Space -> Left Ctrl + Left Alt + Space */
        rc |= send_vk(VK_LCONTROL, 0, 0);
        Sleep(20);
        rc |= send_vk(VK_LMENU, 0, 0);
        Sleep(20);
        rc |= send_vk(VK_SPACE, 0, 0);
        Sleep(hold_ms);
        rc |= send_vk(VK_SPACE, 0, 1);
        Sleep(20);
        rc |= send_vk(VK_LMENU, 0, 1);
        Sleep(20);
        rc |= send_vk(VK_LCONTROL, 0, 1);
    }
    return rc;
}
