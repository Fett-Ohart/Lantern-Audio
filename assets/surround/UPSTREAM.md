# Surround data from SADIE II

`sadie-ii-d1.f32` is a small part of the SADIE II Database, version 2-2, by
the AudioLab, Department of Electronic Engineering, University of York:
Copyright 2018, University of York, Apache License 2.0 (LICENSE-APACHE here,
the file from the record itself; the data file says the same inside).

- Record: https://zenodo.org/records/12092466 (DOI 10.5281/zenodo.12092466)
- File: `D1_HRIR_SOFA.zip`, MD5 4850c1eb8e63e2d4f605edcdb4d5c883 as the
  record lists, SHA-256
  366321fa78f211bacc0ec6bea96701625b196a5db54ec16748b0eab0b9705f75
- In it: `D1_48K_24bit_256tap_FIR_SOFA.sofa`
- Paper: https://doi.org/10.3390/app8112029

It says what a sound from each direction becomes at the two ears of a dummy
head (a Neumann KU 100). Lantern Audio uses it to play 7.1 game sound in
plain headphones (`src/surround.rs`).

## Our changes

- Only 7 of the 8802 directions: 30, 330, 0, 135, 225, 90 and 270 degrees at
  ear height, for the front left and right, centre, rear and side speakers.
- All turned down by one and the same amount, and saved as 32-bit floats:
  for each speaker 256 samples for the left ear, then 256 for the right.

`tools/surround/make_table.py` makes the file from York's again.
