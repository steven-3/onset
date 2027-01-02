# Privacy on iPhone

What Onset for iPhone does with what you say and type. The app is in development. This page changes with it.

**Onset has no account, no server, no ads and no analytics.** Nothing you say or type is sent to us or to anyone else.

## What you say

- The microphone is open while you dictate. If you let Onset stay ready, it is also open for the time you chose, and iOS shows the orange dot. Sound from that time is thrown away until you tap Dictate.
- Apple's on-device recognizer turns the sound into text on your iPhone.
- On the page "Compare with Apple's keyboard" the microphone and the motion sensor are on while you measure. Onset keeps loudness and shake as numbers until you leave the page, and nothing else.
- Sound is never written to a file.
- If you turn on "Write only my voice", Onset compares the voices it hears with yours, on your iPhone, and leaves out the words of other people. It is off until you turn it on. What it keeps for that is described below.
- If you use Apple Intelligence to rewrite, Apple's on-device model does it.

## What you type

The keyboard does not record what you type, except which emoji you used last (see below). It reads the few words around the cursor that iOS shows to every keyboard, to put your dictation in the right place and to suggest words. It does not keep them, with one exception: "Learn from your corrections". When you put a name right in text that Onset has just written for you, Onset adds that name, and what it had written in its place, to your Vocabulary. For three minutes after a dictation it looks at the words around the cursor for that, never in a field that is private, and not while History is off. The bar tells you each time and offers Undo. You can turn this off in Settings. It learns how far beside the keys your thumbs land, and keeps that as 24 numbers in its own storage. No letter and no word can be read from them. iOS does not tell Onset which app you are in, and it shows its own keyboard for hidden passwords.

## What is kept, on your iPhone

- **History:** the words you said, the text Onset wrote, the mode, the time and how long you talked. Until you delete it. You can turn History off in Settings. What you say for a password, a one-time code or a card number is not kept (see below). When the keyboard cannot listen and you open Onset to do it, the words are in Onset's History until the keyboard has them. Then the keyboard saves its own copy, and Onset deletes the first one, at the latest when you next open Onset.
- **Notes:** what you dictate in the Onset app or type into a note, and when you made it. Text only. Until you delete the note, also when History is off. What you dictate into a note is not in History too.
- **Vocabulary:** the words you taught Onset, and names you put right after a dictation (see "What you type").
- **Your settings.**
- **How your voice sounds:** only while "Write only my voice" is on. From each of your last six dictations in which nobody else talked, 192 numbers that describe your voice. Numbers like these can be used to recognize a person, so treat them as personal. No sound and no word can be made from them again. Onset uses them for nothing but this setting. They are in the folder that Onset and its keyboard share, in no backup, in no log, and they are never sent anywhere. Onset deletes them when you turn the setting off.
- **How fast the keyboard began to listen:** for your last 20 dictations in the keyboard, when you tapped, how long each step took, whether it was the iPhone's microphone or a headset's, how long the dictation before took to give the sound back to other apps, and whether memory was short. No words, no app, and not the name of a headset. You can see and copy it under Settings, About Onset, Dictation starts.
- **Emoji:** the 40 you used last and the skin tones you chose, so that the emoji keys can show them first. In the keyboard's own storage, which no other app reads. Not those you put into a password, a one-time code or a card number.
- **Words on their way:** what the Onset app hears for the keyboard, and text iOS did not let Onset copy yet while "Tap to copy" shows. Also when History is off. With History off also the words of your newest dictation in the keyboard, because iOS may end a keyboard in the middle of a sentence. The next keyboard then has them under "Insert last". Onset deletes them as soon as they are in the text field, and a minute after nobody came for them. If iOS has stopped Onset by then, they go the next time you open Onset, and words for the keyboard also when the keyboard next opens.
- **Words iOS cut short:** if iOS ends the Onset app while you talk, the words so far stay on your iPhone until Onset runs again. Then they go to History. With History off, Onset shows them when you next open it, and deletes them once you copy them, tap Done, or the keyboard has them. The same goes for words that Onset heard for the keyboard and that still waited for it when you began to dictate something else.
- **A password, a one-time code or a card number:** never in History, in a note, under "Insert last" of another field, on the Lock Screen or on the clipboard, unless you tap Copy yourself. This works if the app you are in tells iOS that the field is one. When you open Onset to talk, the keyboard tells it that the field is private, and nothing else about it. The words then go to the keyboard only when it is over such a field again. Until then they are in the file the app and the keyboard share. Onset deletes them when the keyboard has them, when the minute is over, or when iOS is about to stop Onset, whichever comes first. If you are not back in time, you say them again. If iOS ends Onset while you talk, they are gone. If it ends Onset after that and before the keyboard has them, the keyboard can still take them within the minute. If it does not, the file goes the next time Onset or its keyboard opens, and nobody is offered the words.

Words that did not get into a text field, or that you cancelled, also stay under "Insert last" while the keyboard runs. That is in memory only, until you insert them, other words take their place or iOS ends the keyboard. Words for a password, a one-time code or a card number show there only in the field they were for.

Notes are in a folder that only the Onset app can open. The rest is in one that its keyboard and its widgets can open too. iOS encrypts both until you first unlock the iPhone after a restart. A backup of your iPhone can include them, except how your voice sounds. Deleting Onset deletes them.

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
