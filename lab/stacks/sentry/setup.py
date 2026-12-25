# The user administrator, the organization `lab` and the project `tpch`, whose DSN is the one of the Collector and of issues.py.
# It can run again: what exists stays. (`manage.py shell` reads it from its input: no blank line inside a block.)
from uuid import UUID
from allauth.account.models import EmailAddress
from apps.organizations_ext.models import Organization
from apps.projects.models import Project, ProjectKey
from apps.teams.models import Team
from apps.users.models import User

email = "administrator@example.com"
user = User.objects.filter(email=email).first() or User.objects.create_superuser(email=email, password="administrator")
EmailAddress.objects.get_or_create(user=user, email=email, defaults={"primary": True, "verified": True})
org, _ = Organization.objects.get_or_create(slug="lab", defaults={"name": "lab"})
member = org.organization_users.filter(user=user).first() or org.add_user(user)
# the first project of the database: its id is 1
project, _ = Project.objects.get_or_create(slug="tpch", organization=org, defaults={"name": "tpch"})
team, _ = Team.objects.get_or_create(slug="lab", organization=org)
team.members.add(org.organization_users.get(user=user))
team.projects.add(project)
ProjectKey.objects.filter(project=project).update(public_key=UUID("1ab00000000000000000000000000001"))
print("project", project.id, ProjectKey.objects.get(project=project).get_dsn())
