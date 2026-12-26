//! R&C3 (PAL SCES-52456) disc layout facts for the shared decoders. R&C3 levels are not ISO files: a level
//! table names each level's record sector, and the record points at a LEVELn.WAD-shaped run of sectors (our notes). The
//! level data itself is R&C2's (`Game::Rc3` = `rc2_family`), so the R&C2 loader builds the `Level` from the same image.

pub mod level;
