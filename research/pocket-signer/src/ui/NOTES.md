# ui: screens, main loop, link port, demo messages
Files: main.asm (screens), core.asm (bank 0: start, interrupts, link port, progress hook), lines.asm (reader's rows -> screen, reasons in words),
stubs.asm (stand-ins for a build without reader or signer), gfx.py + font.txt (own font, snake, title: all drawn by this code), demos.py, link.py, sol.py, uitest.py.
The build is ../../build.sh, the test of the whole ROM ../../check/joined.py.

## Rules that the code keeps
- Sign is reached only from the page screen, when all of this is true: status of the reader 0; the TEST KEY is one of the message's signers;
  the last row was on the screen (moves are at most 14 of 15 rows, so no row is jumped over); then a NEW press of A, held alone for 120 pictures (2.0 s).
- The link port takes a frame only on the choice screen. From the last byte of a frame on, nothing can write into the message.
  A CRC-16 of the message is taken before reading and compared before signing (against bugs, it is no protection against an attacker).
- After signing the public key of the signer is compared with the TEST KEY. If it differs, the signature is dropped.
  The cartridge doesn't verify its own signature; the host does (link.py check).
- After a row with a warning (style 6) was shown, the bar on top says WARNING instead of READ ALL until the end. Warnings: unknown program or call, amount
  without decimals, and every call that hands over control (change of an authority, of the owner program, of a nonce or stake owner, a spender for tokens),
  an account that stands only in a lookup table (TABLE n ENTRY k), and a durable nonce.

## Link port
Host gives the clock, 8192 Hz, and must leave at least 1 ms between two bytes (the screen copy in vblank can hold the serial interrupt up for about 0.6 ms).
While the cartridge reads or signs (interrupts are off) it doesn't answer; the host goes on clocking and looks for "RSG1" and the right CRC.
It can start to listen again in the middle of a byte. Then everything it sends is late by 1 to 7 bits (link.py finds an answer like that), and the host has to
send the missing bits once before its next frame. Our emulator only moves whole bytes, so this isn't tested.
Statuses: 0 signed, 1 person said no, 2 device refused (reason 1-11 = code of the reader, 253 wrong key from the signer, 254 message changed, 255 TEST KEY is no signer).

## Times (our emulator, double speed 2.097 MHz)
Reading: demos 0.12-0.19 s, 4096 bytes with a long memo 0.23 s, v0 messages with about 200 table accounts 1.4-1.9 s. The reader keeps 64 rows;
every new window runs the whole reader again and takes that long ("ONE MOMENT"); a button press in that time is lost.
Signing, the routine alone: first signature after power-on 4.4 s (it makes its key), later ones 2.5 s (320 bytes). On the screen, from SIGNING to SIGNED, it's 5.4 s and 3.3 s (202 bytes).

## Not done
- No real Chromatic, no real cable, no USB adapter program. link.py makes and checks files, it doesn't drive a port.
- The timing of the link port at the limit (no pause between bytes) isn't tested; the emulator starts the next byte only when the cartridge is ready.
- Nothing of this part is proven. It is tested only.
