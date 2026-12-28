# What Onset sees and keeps

This is about the Mac app. The iPhone app has [its own page](apps/ios/PRIVACY.md).

## Your voice

Onset turns it into text on your Mac. The recording is never written to disk and never sent anywhere.

When you turn on Settings > General > **Write only my voice**, Onset keeps about six seconds of how you sound in memory, taken from dictations in which nobody else talked. That is how it tells you from other people. It is never written to disk, and it is gone when you turn the setting off or quit Onset.

## The window you dictate into

When you hold the key, Onset reads the text of the window in front: what is visible in it, and a little text on each side of the cursor. That is how it knows that you said "Opus 5.6" and not "Hope it's top and six", and how to spell the name of the person whose mail you answer. It uses the Accessibility permission you gave it to paste. It takes no picture of your screen and asks for no permission to record it.

- **It is gone after the dictation.** The text is in memory while you talk and until your words are pasted. It is not written to a file, to History or to the log.
- **It stays on your Mac.** No service gets it, not even in a mode that you have connected to one, or when one fixes your slips. Your own words go to that service, with a name spelled as the window shows it when you said that name.
- **Some windows are never read:** a window whose focused field is a password field, one that Onset cannot tell from a password field while macOS protects typing (secure input), password managers (the ones Onset knows, and every app that says so in its name), and private browser windows. A password field anywhere else in the window is left out. Safari, Chrome, Brave and Edge tell Onset whether a window is private. Other browsers do not, so Onset reads nothing in them.
- **You can turn it off:** Settings > General > **Use names from your screen**. Then no window is read at all.

Chrome, Brave and Edge make the text of a page readable only when an app turns that on in the browser. Onset does not, so it reads a page there only when something else, such as VoiceOver, has turned it on.

## The text you just dictated

For up to three minutes after a paste, Onset looks at the words it typed and up to about 100 characters on each side, to see whether you correct the spelling of a name. It keeps only the pair it learned, such as "Katelyn" and "Kaitlyn", in your Vocabulary. Settings > General > **Learn from your corrections** turns that off.

It also reads the name of the app in front, the title of its window and in a browser the site of the page, to choose a style, and the names of the other apps that run, to spell them. The name on your account on this Mac is used to spell it under a mail. None of that is kept beyond the style and the app a dictation in History was written for.

## What is kept

History keeps the text of your dictations until you delete it or the time you set is over. Settings > Privacy turns it off. When you ask Buddy what you dictated before, Onset looks in History on your Mac and shows it on the card. Neither that question nor what it finds goes to a service, also not with a question you ask after it. Everything Onset keeps is in `~/Library/Application Support/Onset` on your Mac. Keys for services are in the Keychain, and so is the sign-in to ChatGPT: its tokens, the email address of the account, and a random number that names this Mac to OpenAI. The sign-ins to your T3 Codes are there too.

With **Calendar** or **Reminders** on in Settings > Helper, Onset reads the events and reminders from yesterday to two weeks from now on this Mac, to tell you shortly before something starts and to answer questions about your week. macOS asks you first. They stay in memory, go into no file and no log, and are sent nowhere, except as the next section says for a question about your day. **Done** marks the reminder as done, and Onset changes nothing else by itself. So that a new start does not tell you the same again, `settings.json` keeps for three days which ones it told you, as numbers made from their ids and times. Both are off until you turn them on.

What you say with **Talk to Onset** (Settings > Helper, off until you turn it on) is recognized on your Mac like a dictation, and then it is gone: it is not typed, not in History and not in the log. The text field and the window in front are not read for it. "Remind me" adds a reminder to Reminders, and macOS asks you at the first one. **Undo** takes it out again. A screenshot is taken by macOS itself, only when you ask for one, and goes where your screenshots always go. macOS asks you at the first one. Onset does not look at the picture, but shows it to you when you ask for your last screenshot. It knows only the ones it took since it started, and no other picture on your Mac.

Asked for the battery, the storage or the volume, Buddy reads them from macOS and shows them. Asked to play, pause or skip, he tells Music or Spotify, whichever plays, and reads whether it plays, with the title and the artist, for the card. macOS asks you first, once for each of the two. None of that is kept or sent. He does not know the name of your Wi-Fi: macOS tells it only to apps that may know where you are, and Onset never asks for that.

## What leaves your Mac

- Searching for or downloading a model asks Hugging Face, when you do it.
- A mode that you connect to a language model service sends the text of each dictation in that mode to it, with spellings from your Vocabulary.
- **Continue with ChatGPT** signs you in at OpenAI, in your browser. Onset asks for your name and email address, which come with every sign-in, and for the use of your ChatGPT plan. It gets neither your password nor your conversations. A mode that you pick ChatGPT for then sends the text of each dictation in that mode to OpenAI, with the request not to store it. When you hold the key in such a mode, or with ChatGPT picked under **Fix slips with a service**, Onset opens the connection to OpenAI ahead. Nothing you say goes over it before your words are written down. **Disconnect** ends the sign-in at OpenAI and deletes the tokens on your Mac. The account's address stays in the Keychain for the next sign-in.
- With Settings > General > **Fix slips with a service** set to a service, the text of a dictation in which you seem to take something back ("no wait", "I meant", "scratch that", "sorry") goes to it once, right after you let go of the key, whatever the app, the style or the mode. That is how "no wait, I meant Wednesday" is understood. Every other dictation stays on your Mac. Names are spelled as your window shows them, and nothing else of the window goes along. It is off until you pick a service. Nothing is sent while you talk, from a password field, in the mode Raw, in a language other than English, or when you cancel before it was sent. What was heard stays in your History, and History says that a service worked on the text.
- With Settings > Helper > **Answer questions** set to a service, a question you ask with **Talk to Onset** goes to it: your words, with the date and the time. Only when the question is about your day, the titles and times of your events and reminders for the next two weeks and the titles of threads that wait go along. Places, notes, people and links never do. With **See the window in front** on, which is off until you allow it, a question about what is on your screen also sends the text of the window in front, once and only for that question and what you ask after it on the same card. Password fields, password managers and private windows are never read, and codes and keys are taken out as well as Onset can tell them. It is kept nowhere. Commands such as "remind me at 5" or "what's next" are understood on your Mac and go nowhere. It is off until you pick a service.
- To answer such a question, ChatGPT and Claude may search the web themselves. With a **Web search** connected on the Buddy page, Onset searches instead, with your own key for Parallel: a few search words that the service writes for your question go to Parallel, and what it finds goes to the service. A question about your day, and whatever you ask after it on the same card, is never searched for. The key is in the Keychain. **Disconnect** deletes it. A page that an answer names opens only when you click it. **Web search** is off until you connect it.
- When you ask Buddy for the weather, Onset asks Open-Meteo for it: the name of the place, then its coordinates as Open-Meteo gave them, and nothing else of your question. As with every request on the internet, Open-Meteo sees your IP address. Onset never uses Location Services. It keeps the last place you named in `settings.json`, for a question without one, until you click **Forget** on the Buddy page.
- When you ask Buddy for a picture, Onset asks Wikipedia for a page about it: the subject you named and nothing else of your question. The pictures come from the servers of Wikimedia, are only shown on the card and go into no file. Wikipedia sees your IP address. A page opens only when you click it.
- When you ask Buddy where something is, or for places such as "sushi in Lisbon", macOS asks Apple's maps for them: what you look for and the place you named. Your location is not sent, and Onset never asks macOS for it. Maps opens only when you click.
- With a **T3 Code** connected in Settings > Helper, Onset keeps a connection to that address and reads the title, the project and the last question of threads that wait for you, have finished or have failed. It only reads, and sends nothing you say. What it read is shown and then forgotten: it is not in History and in no log. **Disconnect** ends the sign-in there and deletes it on your Mac. It is off until you connect one.
- Looking for updates asks GitHub, when **Check automatically** is on. It sends the version of Onset and nothing about you.
