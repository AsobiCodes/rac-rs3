--!strict
-- What an update did to the ids of nodes, perks and choices. An id that was once in a release stays for ever, or has a row here.
-- tree: the number of the tree; one more whenever `changes` gets a new entry.
-- changes[N]: what became of ids when tree N came out: ["weapon/id"] = "weapon/new id" (moved: it stays bought), or false (gone: its price
-- comes back). A choice is written "weapon/@level/a" or "weapon/@level/b", Ratchet's nodes "ratchet/id".
return {
	tree = 1,
	changes = {} :: { [number]: { [string]: string | false } },
}
