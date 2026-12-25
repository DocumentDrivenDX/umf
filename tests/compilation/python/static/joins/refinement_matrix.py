from refinement_shop import Order
from umf_access.dsl import Terminal, count, query
class One: pass
class Two: pass
class Three: pass
one,two,three=Order.alias(One),Order.alias(Two),Order.alias(Three)

@query
def one_required_s0_required_default_rows() -> Terminal[list[tuple[str, str, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_required_s0_required_default_grouped() -> Terminal[list[tuple[str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(Order.c.peer.to_alias(two)).select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def one_required_s0_required_left_rows() -> Terminal[list[tuple[str, str, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_required_s0_required_left_grouped() -> Terminal[list[tuple[str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(Order.c.peer.to_alias(two), how="left").select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def one_required_s0_optional_default_rows() -> Terminal[list[tuple[str, str, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_required_s0_optional_default_grouped() -> Terminal[list[tuple[str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(Order.c.parent.to_alias(two)).select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def one_required_s0_optional_inner_rows() -> Terminal[list[tuple[str, str, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_required_s0_optional_inner_grouped() -> Terminal[list[tuple[str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(Order.c.parent.to_alias(two), how="inner").select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def one_required_s1_required_default_rows() -> Terminal[list[tuple[str, str, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(one.c.peer.to_alias(two)).select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_required_s1_required_default_grouped() -> Terminal[list[tuple[str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(one.c.peer.to_alias(two)).select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def one_required_s1_required_left_rows() -> Terminal[list[tuple[str, str, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(one.c.peer.to_alias(two), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_required_s1_required_left_grouped() -> Terminal[list[tuple[str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(one.c.peer.to_alias(two), how="left").select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def one_required_s1_optional_default_rows() -> Terminal[list[tuple[str, str, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(one.c.parent.to_alias(two)).select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_required_s1_optional_default_grouped() -> Terminal[list[tuple[str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(one.c.parent.to_alias(two)).select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def one_required_s1_optional_inner_rows() -> Terminal[list[tuple[str, str, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(one.c.parent.to_alias(two), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_required_s1_optional_inner_grouped() -> Terminal[list[tuple[str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(one.c.parent.to_alias(two), how="inner").select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def one_optional_s0_required_default_rows() -> Terminal[list[tuple[str, str | None, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_optional_s0_required_default_grouped() -> Terminal[list[tuple[str, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(Order.c.peer.to_alias(two)).select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def one_optional_s0_required_left_rows() -> Terminal[list[tuple[str, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_optional_s0_required_left_grouped() -> Terminal[list[tuple[str, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(Order.c.peer.to_alias(two), how="left").select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def one_optional_s0_optional_default_rows() -> Terminal[list[tuple[str, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.parent.to_alias(two)).select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_optional_s0_optional_default_grouped() -> Terminal[list[tuple[str, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(Order.c.parent.to_alias(two)).select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def one_optional_s0_optional_inner_rows() -> Terminal[list[tuple[str, str | None, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.parent.to_alias(two), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_optional_s0_optional_inner_grouped() -> Terminal[list[tuple[str, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(Order.c.parent.to_alias(two), how="inner").select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def one_optional_s1_required_default_rows() -> Terminal[list[tuple[str, str, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.peer.to_alias(two)).select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_optional_s1_required_default_grouped() -> Terminal[list[tuple[str, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(one.c.peer.to_alias(two)).select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def one_optional_s1_required_left_rows() -> Terminal[list[tuple[str, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.peer.to_alias(two), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_optional_s1_required_left_grouped() -> Terminal[list[tuple[str, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(one.c.peer.to_alias(two), how="left").select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def one_optional_s1_optional_default_rows() -> Terminal[list[tuple[str, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_optional_s1_optional_default_grouped() -> Terminal[list[tuple[str, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(one.c.parent.to_alias(two)).select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def one_optional_s1_optional_inner_rows() -> Terminal[list[tuple[str, str, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id).limit(3).all()

@query
def one_optional_s1_optional_inner_grouped() -> Terminal[list[tuple[str, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).group_by(Order.c.order_id,one.c.order_id).join(one.c.parent.to_alias(two), how="inner").select(Order.c.order_id,one.c.order_id,count()).limit(3).all()

@query
def two_required_s0_required_default_rows() -> Terminal[list[tuple[str, str, str, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).join(Order.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def two_required_s0_required_default_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def two_required_s0_required_left_rows() -> Terminal[list[tuple[str, str, str, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).join(Order.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def two_required_s0_required_left_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def two_required_s0_optional_default_rows() -> Terminal[list[tuple[str, str, str, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).join(Order.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def two_required_s0_optional_default_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def two_required_s0_optional_inner_rows() -> Terminal[list[tuple[str, str, str, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).join(Order.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def two_required_s0_optional_inner_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def two_required_s1_required_default_rows() -> Terminal[list[tuple[str, str, str, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).join(one.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def two_required_s1_required_default_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def two_required_s1_required_left_rows() -> Terminal[list[tuple[str, str, str, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).join(one.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def two_required_s1_required_left_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def two_required_s1_optional_default_rows() -> Terminal[list[tuple[str, str, str, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).join(one.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def two_required_s1_optional_default_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def two_required_s1_optional_inner_rows() -> Terminal[list[tuple[str, str, str, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).join(one.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def two_required_s1_optional_inner_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def two_required_s2_required_default_rows() -> Terminal[list[tuple[str, str, str, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).join(two.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def two_required_s2_required_default_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def two_required_s2_required_left_rows() -> Terminal[list[tuple[str, str, str, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).join(two.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def two_required_s2_required_left_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def two_required_s2_optional_default_rows() -> Terminal[list[tuple[str, str, str, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).join(two.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def two_required_s2_optional_default_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def two_required_s2_optional_inner_rows() -> Terminal[list[tuple[str, str, str, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).join(two.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def two_required_s2_optional_inner_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def first_optional_s0_required_default_rows() -> Terminal[list[tuple[str, str | None, str, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).join(Order.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def first_optional_s0_required_default_grouped() -> Terminal[list[tuple[str, str | None, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def first_optional_s0_required_left_rows() -> Terminal[list[tuple[str, str | None, str, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).join(Order.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def first_optional_s0_required_left_grouped() -> Terminal[list[tuple[str, str | None, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def first_optional_s0_optional_default_rows() -> Terminal[list[tuple[str, str | None, str, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).join(Order.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def first_optional_s0_optional_default_grouped() -> Terminal[list[tuple[str, str | None, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def first_optional_s0_optional_inner_rows() -> Terminal[list[tuple[str, str | None, str, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).join(Order.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def first_optional_s0_optional_inner_grouped() -> Terminal[list[tuple[str, str | None, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def first_optional_s1_required_default_rows() -> Terminal[list[tuple[str, str, str, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).join(one.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def first_optional_s1_required_default_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def first_optional_s1_required_left_rows() -> Terminal[list[tuple[str, str | None, str, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).join(one.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def first_optional_s1_required_left_grouped() -> Terminal[list[tuple[str, str | None, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def first_optional_s1_optional_default_rows() -> Terminal[list[tuple[str, str | None, str, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).join(one.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def first_optional_s1_optional_default_grouped() -> Terminal[list[tuple[str, str | None, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def first_optional_s1_optional_inner_rows() -> Terminal[list[tuple[str, str, str, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).join(one.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def first_optional_s1_optional_inner_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def first_optional_s2_required_default_rows() -> Terminal[list[tuple[str, str | None, str, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).join(two.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def first_optional_s2_required_default_grouped() -> Terminal[list[tuple[str, str | None, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def first_optional_s2_required_left_rows() -> Terminal[list[tuple[str, str | None, str, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).join(two.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def first_optional_s2_required_left_grouped() -> Terminal[list[tuple[str, str | None, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def first_optional_s2_optional_default_rows() -> Terminal[list[tuple[str, str | None, str, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).join(two.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def first_optional_s2_optional_default_grouped() -> Terminal[list[tuple[str, str | None, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def first_optional_s2_optional_inner_rows() -> Terminal[list[tuple[str, str | None, str, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).join(two.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def first_optional_s2_optional_inner_grouped() -> Terminal[list[tuple[str, str | None, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def second_optional_s0_required_default_rows() -> Terminal[list[tuple[str, str, str | None, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).join(Order.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def second_optional_s0_required_default_grouped() -> Terminal[list[tuple[str, str, str | None, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def second_optional_s0_required_left_rows() -> Terminal[list[tuple[str, str, str | None, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).join(Order.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def second_optional_s0_required_left_grouped() -> Terminal[list[tuple[str, str, str | None, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def second_optional_s0_optional_default_rows() -> Terminal[list[tuple[str, str, str | None, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).join(Order.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def second_optional_s0_optional_default_grouped() -> Terminal[list[tuple[str, str, str | None, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def second_optional_s0_optional_inner_rows() -> Terminal[list[tuple[str, str, str | None, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).join(Order.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def second_optional_s0_optional_inner_grouped() -> Terminal[list[tuple[str, str, str | None, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def second_optional_s1_required_default_rows() -> Terminal[list[tuple[str, str, str | None, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).join(one.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def second_optional_s1_required_default_grouped() -> Terminal[list[tuple[str, str, str | None, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def second_optional_s1_required_left_rows() -> Terminal[list[tuple[str, str, str | None, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).join(one.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def second_optional_s1_required_left_grouped() -> Terminal[list[tuple[str, str, str | None, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def second_optional_s1_optional_default_rows() -> Terminal[list[tuple[str, str, str | None, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).join(one.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def second_optional_s1_optional_default_grouped() -> Terminal[list[tuple[str, str, str | None, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def second_optional_s1_optional_inner_rows() -> Terminal[list[tuple[str, str, str | None, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).join(one.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def second_optional_s1_optional_inner_grouped() -> Terminal[list[tuple[str, str, str | None, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def second_optional_s2_required_default_rows() -> Terminal[list[tuple[str, str, str, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).join(two.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def second_optional_s2_required_default_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def second_optional_s2_required_left_rows() -> Terminal[list[tuple[str, str, str | None, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).join(two.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def second_optional_s2_required_left_grouped() -> Terminal[list[tuple[str, str, str | None, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def second_optional_s2_optional_default_rows() -> Terminal[list[tuple[str, str, str | None, str | None]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).join(two.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def second_optional_s2_optional_default_grouped() -> Terminal[list[tuple[str, str, str | None, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def second_optional_s2_optional_inner_rows() -> Terminal[list[tuple[str, str, str, str]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).join(two.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def second_optional_s2_optional_inner_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.peer.to_alias(one)).join(Order.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_siblings_s0_required_default_rows() -> Terminal[list[tuple[str, str | None, str | None, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).join(Order.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_siblings_s0_required_default_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_siblings_s0_required_left_rows() -> Terminal[list[tuple[str, str | None, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).join(Order.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_siblings_s0_required_left_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_siblings_s0_optional_default_rows() -> Terminal[list[tuple[str, str | None, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).join(Order.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_siblings_s0_optional_default_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_siblings_s0_optional_inner_rows() -> Terminal[list[tuple[str, str | None, str | None, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).join(Order.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_siblings_s0_optional_inner_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_siblings_s1_required_default_rows() -> Terminal[list[tuple[str, str, str | None, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).join(one.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_siblings_s1_required_default_grouped() -> Terminal[list[tuple[str, str, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_siblings_s1_required_left_rows() -> Terminal[list[tuple[str, str | None, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).join(one.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_siblings_s1_required_left_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_siblings_s1_optional_default_rows() -> Terminal[list[tuple[str, str | None, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).join(one.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_siblings_s1_optional_default_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_siblings_s1_optional_inner_rows() -> Terminal[list[tuple[str, str, str | None, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).join(one.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_siblings_s1_optional_inner_grouped() -> Terminal[list[tuple[str, str, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_siblings_s2_required_default_rows() -> Terminal[list[tuple[str, str | None, str, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).join(two.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_siblings_s2_required_default_grouped() -> Terminal[list[tuple[str, str | None, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_siblings_s2_required_left_rows() -> Terminal[list[tuple[str, str | None, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).join(two.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_siblings_s2_required_left_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_siblings_s2_optional_default_rows() -> Terminal[list[tuple[str, str | None, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).join(two.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_siblings_s2_optional_default_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_siblings_s2_optional_inner_rows() -> Terminal[list[tuple[str, str | None, str, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).join(two.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_siblings_s2_optional_inner_grouped() -> Terminal[list[tuple[str, str | None, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(Order.c.optional_peer.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_chain_s0_required_default_rows() -> Terminal[list[tuple[str, str | None, str | None, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).join(Order.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_chain_s0_required_default_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_chain_s0_required_left_rows() -> Terminal[list[tuple[str, str | None, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).join(Order.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_chain_s0_required_left_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_chain_s0_optional_default_rows() -> Terminal[list[tuple[str, str | None, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).join(Order.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_chain_s0_optional_default_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_chain_s0_optional_inner_rows() -> Terminal[list[tuple[str, str | None, str | None, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).join(Order.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_chain_s0_optional_inner_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(Order.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_chain_s1_required_default_rows() -> Terminal[list[tuple[str, str, str | None, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).join(one.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_chain_s1_required_default_grouped() -> Terminal[list[tuple[str, str, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_chain_s1_required_left_rows() -> Terminal[list[tuple[str, str | None, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).join(one.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_chain_s1_required_left_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_chain_s1_optional_default_rows() -> Terminal[list[tuple[str, str | None, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).join(one.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_chain_s1_optional_default_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_chain_s1_optional_inner_rows() -> Terminal[list[tuple[str, str, str | None, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).join(one.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_chain_s1_optional_inner_grouped() -> Terminal[list[tuple[str, str, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(one.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_chain_s2_required_default_rows() -> Terminal[list[tuple[str, str, str, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).join(two.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_chain_s2_required_default_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.peer.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_chain_s2_required_left_rows() -> Terminal[list[tuple[str, str | None, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).join(two.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_chain_s2_required_left_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.peer.to_alias(three), how="left").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_chain_s2_optional_default_rows() -> Terminal[list[tuple[str, str | None, str | None, str | None]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).join(two.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_chain_s2_optional_default_grouped() -> Terminal[list[tuple[str, str | None, str | None, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.parent.to_alias(three)).select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()

@query
def optional_chain_s2_optional_inner_rows() -> Terminal[list[tuple[str, str, str, str]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).join(two.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,three.c.order_id).limit(3).all()

@query
def optional_chain_s2_optional_inner_grouped() -> Terminal[list[tuple[str, str, str, int]]]:
    return Order.objects.join(Order.c.parent.to_alias(one)).join(one.c.parent.to_alias(two)).group_by(Order.c.order_id,one.c.order_id,two.c.order_id).join(two.c.parent.to_alias(three), how="inner").select(Order.c.order_id,one.c.order_id,two.c.order_id,count()).limit(3).all()
