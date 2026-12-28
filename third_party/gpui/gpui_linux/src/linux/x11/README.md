# X11 frames

An `Expose` only asks the frame timer for a frame, it never draws from the loop that reads X events. A page that moves uncovers part of its window, so a frame drawn there moved the page again and the loop went on until the animation ended. Chromium shares the thread and got no turn, so the page kept its old size (#17233).

# X11 window placement

A window manager can move and resize a window before publishing its state. Keep the last confirmed normal frame through that sequence, and use the frame before a state-first resize when the user maximizes immediately after resizing (#15465).

Call `confirm_window_bounds()` when saving a settled frame. If an external maximize sends geometry first, X11 cannot distinguish a just-finished resize from an intermediate step of that maximize. If geometry only changes before the state, the last confirmed frame wins. If it changes on both sides, use the frame immediately before the state change.

Property notifications carry the atom but no value. If a focus notification is still queued when the window manager publishes maximization, both notifications can read the same maximized state. The restore frame then stays at the confirmed size. For a framed window whose live size has already advanced, X11 also lacks the old screen position unless the manager sends a synthetic configure.

A frame change on each side of a state notification can mean a quick resize and maximize, or a maximize and quick restore. When the state clears before either frame settles, use the latest geometry provisionally until the restore configure arrives. Three geometry-first toggles before any save can therefore mistake the last maximize for a restore. Switching between fullscreen and maximized preserves the normal frame. When fullscreen clears first, retain its earlier geometry so the second clear can recognize a restore that already arrived (#15465). If the two clears are separate actions within the save delay, the maximized frame can appear as the normal frame until the restore configure arrives (#15492). Maximization axes and GTK tile edges can describe one action across several properties, so only the first constraint starts the transition and only the last one ends it.

If no configure arrives within the 250 ms save delay, an entering window keeps its last confirmed normal frame and a restoring window accepts its live geometry. A later restore configure updates the saved frame again. An app request during a pending restore leaves the frame untouched. Only deduplicate observations while a save is pending, since clearing a tile can change the state without changing either reported rectangle.

# X11 file drag

A drag of files out of Ardia has its own hidden window, which stays for ten minutes after the drag. The windows of all older drags go with it. Once the window that owned the drag selection is gone, the X server sends no message when another program takes it, so an older drag still kept could hand its file to an app that asks for that program's drag. An app that answers a window that is gone gets an X error, and that ends a plain Xlib app (#17002).

When another program takes the drag selection, a drop not sent yet is given up, since the app would ask that program for the files. If Ardia has the selection again by the time it hears of this, the drop goes on. A drag still held goes on, because a drop back into Ardia needs no selection (#17002).

While a file drag out is held, no window hears anything of another program's drag, and that program is told no. GPUI has one drag at a time: it would take what comes in for the dragged file, and a leave would take that file away from the window it is over. With a slow program all of this can come late, after its own drag is long over. The drag still notes each message, and from its start on the windows count as knowing nothing: once it is over, the program's next move or drop tells the window from the beginning, and a leave of something it never heard of is not told (#17002).

Ardia's own windows never get the files of a drag out through the drag selection. They ask it only for another program's data, and Ardia owns it from the start of a drag out until another program takes it, so a slow program's late move would get one of our files as its data. Such a request gets nothing, whatever its time, and that program's drag ends as not taken. Its next one enters anew and is read as usual. Any other window that asks with a time from when another program had the selection gets nothing either, even if Ardia has it again since. Ardia may read that it lost the selection only after its next drag has taken it back. The X server's message names the hidden window that lost it, so it counts for that drag and all older ones, and never for the newer drag. One that another program sent doesn't count (#17002).

An app's answer doesn't say which place it is about, so a drag asks about one place at a time. A question stays open until 20 ms after the first answer, because some apps answer twice, first no, then yes. Until then the app gets no other place and no leave, even if the pointer is already elsewhere: browsers may not answer a place that a leave follows, and Qt skips to the newest place in its queue. The pointer moves on without an answer only at the release over another window, or when the app has been silent for a second, so that one that hangs doesn't hold up the next. While a question is open, a drag keeps only the pointer's place and looks up what lies there when it moves on, since a window can open or close meanwhile. After the release it doesn't look again, or a file could go to a window it wasn't let go over. A hidden window for each visit would tell the answers apart, too, but Mutter only listens to the window that owns the drag selection (#17002).

An app that says no after the release is asked up to 25 more times, since a page says no until its process has looked at the file (#17002).

Only a copy is offered, so an app that answers with a move gets no drop: it could take the file out of Downloads. An app that asks for the files without a time while two of its drops are open gets nothing, since that is safer than the wrong file. Only if the windows of all but the newest are gone does it get the newest one, since an app can close a window without finishing its drop (#17002).

The drag's timers run on GPUI's executor. A calloop timer goes off late when Ardia runs inside the engine's event loop, because nothing wakes that loop for it (#17002).

While the drag's grabbed Escape is down, the X server sends Ardia no raw key releases. So the drag hands each release it gets instead to `fast/x11_key_repeats.rs`, or a key let go meanwhile would count as held (#17002).

# X11 window outline

A window that was rounded never goes back to having no outline. Maximized, it gets one rectangle of its full size. GNOME turns the outline into a mask and, for a window without its frame, doesn't clear the mask when the outline goes away. If it had already drawn the window at its new size, the window stayed cut to its old one (#17625).

# X11 page windows

A page shown with a hole in it has no window background. When a shape change uncovers more than 25 rectangles, the X server wipes the box around all of them, and a rounded hole that moves while the page gets wider turned most of the page black until Chromium drew again. The background comes back when the page or its window hides or the hole closes, so a page that hasn't drawn yet never shows old pixels. X11 can't say which background a window had, so the page gets pixel 0 back, the one Chromium makes its page windows with (#17282). Where the first frame is watched (`native_views/first_frame.rs`), it gets its host's colour instead, and a page that goes up over another in a tab switch has none, so the old page stays in view until the new one draws. If it hasn't drawn when the switch reaches its limit (`SWITCH_HOLD_TIMEOUT` in `crates/ardia-ui/src/window/switch_hold.rs`), its host gets its colour back, and so does the page unless it has a hole. If the page still hasn't drawn `GRACE_BEFORE_A_WIPE` later, once the waiting events are read, it is cleared to that colour (#16668).

# A page's first frame

XDamage also reports what the X server does itself: moving a page, or a menu closing over it. So a report counts as the first frame only if it spans three quarters of one side and a quarter of the other of what showed when the watch was armed, and came before GPUI's next change to the page. Every change arms a new watch and asks the page to draw. The replaced watches keep counting for what they saw before the change, because a busy main thread reads a frame's report after it has already handled the page's next shape change; without that, a page that had drawn was cleared when the switch reached its limit (#16668). A replaced watch is forgotten at the first report from a newer one, since X sends reports in order. A page is cleared only after the waiting events are read, for the same reason. A frame that reaches the X server between that read and the clear is still wiped, and drawn again when the page answers the request that follows.
