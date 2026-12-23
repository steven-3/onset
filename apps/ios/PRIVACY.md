# Privacy on iPhone

What Onset for iPhone does with what you say and type. The app is in development. This page changes with it.

**Onset has no account, no server, no ads and no analytics.** Nothing you say or type is sent to us or to anyone else.

## What you say

- The microphone is open while you dictate. If you let Onset stay ready, it is also open for the time you chose, and iOS shows the orange dot. Sound from that time is thrown away until you tap Dictate.
- Apple's on-device recognizer turns the sound into text on your iPhone.
- Sound is never written to a file.
- If you use Apple Intelligence to rewrite, Apple's on-device model does it.

## What you type

The keyboard does not record what you type. It reads the few words around the cursor that iOS shows to every keyboard, to put your dictation in the right place and to suggest words. It does not keep them. iOS does not tell Onset which app you are in, and it shows its own keyboard for passwords.

## What is kept, on your iPhone

- **History:** the words you said, the text Onset wrote, the mode, the time and how long you talked. Until you delete it. You can turn History off in Settings.
- **Notes:** what you dictate in the Onset app or type into a note, and when you made it. Text only. Until you delete the note, also when History is off. What you dictate into a note is not in History too.
- **Vocabulary:** the words you taught Onset.
- **Your settings.**
- **Words on their way:** what the Onset app hears for the keyboard, and text iOS did not let Onset copy yet while "Tap to copy" shows. Also when History is off. A minute after nobody came for them, Onset deletes them. If iOS has stopped Onset by then, they go the next time Onset runs, and words for the keyboard also when the keyboard next opens.
- **Words iOS cut short:** if iOS ends Onset while you talk, the words so far stay on your iPhone until Onset runs again. Then they go to History. With History off, Onset shows them when you next open it, and deletes them once you copy them, tap Done, or the keyboard has them.

Notes are in a folder that only the Onset app can open. The rest is in one that its keyboard and its widgets can open too. iOS encrypts both until you first unlock the iPhone after a restart. A backup of your iPhone can include them. Deleting Onset deletes them.

Text you copy goes to the clipboard, where other apps can read it.

## The internet

Onset itself makes no connection. When you choose a language, iOS downloads its speech files from Apple.

## Full Access

iOS asks for Full Access before a keyboard may use the microphone or save to History, and the same switch would let it use the internet. Onset uses it for the first two only. Without it the keys work and dictation does not.

## For App Store Connect

"Data Not Collected". No tracking. Each program has a `PrivacyInfo.xcprivacy` that names the three kinds of API Apple asks a reason for:

| API | Reason | Used for |
| --- | --- | --- |
| User defaults | `1C8F.1`, `CA92.1` | Settings, shared in the App Group or the program's own |
| File timestamps | `C617.1` | When a file of History or a note changed, to find new ones without reading them all. Also `fstat`, linked by the Rust standard library, which reads the size of the program's own file when it writes a crash trace |
| Time since start | `35F9.1` | Timing a dictation and the bar's messages |

`make check-ios` compares these with what each program links.
