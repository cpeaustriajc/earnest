import { m } from "@earnestjs/model";

export const Bill = m.model("Bill", {
	total: m.int(0, 3).initial(0),
});

export const charge = m.action(Bill, "the till adds the tax", {
	when: (state) => state.total < 3,
	changes: (state) => ({ total: state.total + surcharge }),
});

export const low = m.rule(Bill, "The bill is never above three", (state) => state.total <= 3);
